use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::lang::{
    AssignOp, BinOp, Expr, ParsedStateActions, Stmt, UnOp,
    parse_state_actions, parse_stmts, parse_transition_label,
};
use crate::model::{
    Chart, DataType, Decomposition, Endpoint, JunctionId, JunctionKind, StateId, TransitionId,
    TtCell, Value,
};

pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_underscore = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "chart".to_string()
    } else {
        out
    }
}

fn sanitize_ident(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if i == 0 && ch.is_ascii_digit() {
                out.push('_');
            }
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "Chart".to_string()
    } else {
        out
    }
}

fn c_type(dt: DataType) -> &'static str {
    match dt {
        DataType::Float => "double",
        DataType::Int => "int64_t",
        DataType::Bool => "bool",
    }
}

fn rust_type(dt: DataType) -> &'static str {
    match dt {
        DataType::Float => "f64",
        DataType::Int => "i64",
        DataType::Bool => "bool",
    }
}

fn fmt_val(v: Value, dt: DataType) -> String {
    match dt {
        DataType::Float => format!("{:.4}", v.as_f64()),
        DataType::Int => format!("{}", v.as_i64()),
        DataType::Bool => if v.as_bool() { "true" } else { "false" }.to_string(),
    }
}

struct CodegenMeta {
    cname: String,
    is_parallel: bool,
    roots: Vec<StateId>,
    state_idx: HashMap<StateId, usize>,
    rust_state_names: HashMap<StateId, String>,
    c_state_names: HashMap<StateId, String>,
    root_of: HashMap<StateId, StateId>,
    state_actions: HashMap<StateId, ParsedStateActions>,
    deep_history_parents: Vec<StateId>,
    sym_fields: HashMap<String, String>,
    enum_types: HashMap<String, String>,
    struct_types: HashMap<String, String>,
}

impl CodegenMeta {
    fn new(chart: &Chart) -> Self {
        let cname = sanitize_ident(&chart.name);
        let is_parallel = chart.decomposition == Decomposition::Parallel;
        let roots = chart.children_of(None);

        let mut state_idx = HashMap::with_capacity(chart.states.len());
        let mut rust_counts: HashMap<String, usize> = HashMap::new();
        let mut c_counts: HashMap<String, usize> = HashMap::new();
        c_counts.insert("NONE".to_string(), 1);

        for (i, st) in chart.states.iter().enumerate() {
            state_idx.insert(st.id, i);
            let r_base = sanitize_ident(&st.name);
            *rust_counts.entry(r_base.clone()).or_insert(0) += 1;
            let c_base = r_base.to_uppercase();
            *c_counts.entry(c_base).or_insert(0) += 1;
        }

        let mut rust_state_names = HashMap::with_capacity(chart.states.len());
        let mut c_state_names = HashMap::with_capacity(chart.states.len());
        for st in &chart.states {
            let r_base = sanitize_ident(&st.name);
            let r_name = if rust_counts.get(&r_base).copied().unwrap_or(0) > 1 {
                format!("{}_{}", r_base, st.id)
            } else {
                r_base.clone()
            };
            rust_state_names.insert(st.id, r_name);

            let c_base = r_base.to_uppercase();
            let c_name = if c_counts.get(&c_base).copied().unwrap_or(0) > 1 {
                format!("{}_{}", c_base, st.id)
            } else {
                c_base
            };
            c_state_names.insert(st.id, c_name);
        }

        let mut root_of = HashMap::with_capacity(chart.states.len());
        for st in &chart.states {
            if let Some(&r) = chart.ancestors_of(st.id).first() {
                root_of.insert(st.id, r);
            }
        }

        let mut state_actions = HashMap::with_capacity(chart.states.len());
        let mut deep_history_parents = Vec::new();
        for st in &chart.states {
            if let Ok(parsed) = parse_state_actions(&st.actions_text) {
                state_actions.insert(st.id, parsed);
            }
            if chart.history_junction_in(st.id) == Some(JunctionKind::DeepHistory) {
                deep_history_parents.push(st.id);
            }
        }

        let mut used_fields: HashSet<String> = [
            "active",
            "entered",
            "exited",
            "ticks",
            "elapsed",
            "event_counts",
            "history",
            "dt",
            "active_state",
            "state_ticks",
            "pending_events",
            "pending_head",
            "pending_len",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        if is_parallel && !roots.is_empty() {
            for rid in &roots {
                if let Some(r) = chart.state(*rid) {
                    let rname = sanitize_ident(&r.name).to_lowercase();
                    used_fields.insert(format!("active_{}", rname));
                    used_fields.insert(format!("ticks_{}", rname));
                }
            }
        }
        for &dh_id in &deep_history_parents {
            used_fields.insert(format!("deep_history_{}", dh_id));
        }
        for msg in &chart.messages {
            let mname = sanitize_ident(&msg.name);
            used_fields.insert(format!("msg_{}_buf", mname));
            used_fields.insert(format!("msg_{}_head", mname));
            used_fields.insert(format!("msg_{}_len", mname));
        }

        let mut sym_fields = HashMap::with_capacity(chart.symbols.len());
        for sym in &chart.symbols {
            let base = sanitize_ident(&sym.name);
            let mut candidate = base.clone();
            let mut suffix = 0usize;
            while candidate.starts_with("prev_")
                || used_fields.contains(&candidate)
                || used_fields.contains(&format!("prev_{}", candidate))
            {
                candidate = if suffix == 0 {
                    format!("{}_sym", base)
                } else {
                    format!("{}_sym_{}", base, suffix)
                };
                suffix += 1;
            }
            used_fields.insert(candidate.clone());
            used_fields.insert(format!("prev_{}", candidate));
            sym_fields.insert(sym.name.clone(), candidate);
        }

        let mut used_types: HashSet<String> = ["State", "Event", "PendingEvent", "StateId"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut enum_types = HashMap::with_capacity(chart.enums.len());
        for edef in &chart.enums {
            let base = sanitize_ident(&edef.name);
            let mut candidate = base.clone();
            let mut suffix = 1usize;
            while used_types.contains(&candidate) {
                candidate = format!("{}_{}", base, suffix);
                suffix += 1;
            }
            used_types.insert(candidate.clone());
            enum_types.insert(edef.name.clone(), candidate);
        }
        let mut struct_types = HashMap::with_capacity(chart.structs.len());
        for sdef in &chart.structs {
            let base = sanitize_ident(&sdef.name);
            let mut candidate = base.clone();
            let mut suffix = 1usize;
            while used_types.contains(&candidate) {
                candidate = format!("{}_{}", base, suffix);
                suffix += 1;
            }
            used_types.insert(candidate.clone());
            struct_types.insert(sdef.name.clone(), candidate);
        }

        Self {
            cname,
            is_parallel,
            roots,
            state_idx,
            rust_state_names,
            c_state_names,
            root_of,
            state_actions,
            deep_history_parents,
            sym_fields,
            enum_types,
            struct_types,
        }
    }

    fn enum_type(&self, name: &str) -> String {
        self.enum_types
            .get(name)
            .cloned()
            .unwrap_or_else(|| sanitize_ident(name))
    }

    fn struct_type(&self, name: &str) -> String {
        self.struct_types
            .get(name)
            .cloned()
            .unwrap_or_else(|| sanitize_ident(name))
    }

    fn sym_field(&self, name: &str) -> String {
        self.sym_fields
            .get(name)
            .cloned()
            .unwrap_or_else(|| sanitize_ident(name))
    }

    fn idx(&self, id: StateId) -> usize {
        self.state_idx.get(&id).copied().unwrap_or(0)
    }

    fn r_variant(&self, id: StateId) -> &str {
        self.rust_state_names
            .get(&id)
            .map(String::as_str)
            .unwrap_or("Empty")
    }

    fn c_enum(&self, id: StateId) -> String {
        let s = self
            .c_state_names
            .get(&id)
            .map(String::as_str)
            .unwrap_or("NONE");
        format!("{}_STATE_{}", self.cname, s)
    }
}

struct FnCtx {
    return_type: DataType,
    locals: HashMap<String, (String, DataType)>,
}

fn build_fn_ctx(f: &crate::model::ChartFunction) -> (Vec<(String, DataType)>, FnCtx) {
    let mut used_idents: HashSet<String> = ["self".to_string(), "result".to_string()]
        .into_iter()
        .collect();
    let mut locals = HashMap::new();
    locals.insert("result".to_string(), ("result".to_string(), f.return_type));
    let mut disambiguated_params = Vec::with_capacity(f.params.len());
    for (pname, ptype) in &f.params {
        let base = sanitize_ident(pname);
        let mut ident = base.clone();
        let mut suffix = 1usize;
        while used_idents.contains(&ident) {
            ident = format!("{}_{}", base, suffix);
            suffix += 1;
        }
        used_idents.insert(ident.clone());
        locals.insert(pname.clone(), (ident.clone(), *ptype));
        disambiguated_params.push((ident, *ptype));
    }
    (
        disambiguated_params,
        FnCtx {
            return_type: f.return_type,
            locals,
        },
    )
}

fn infer_rust_type(expr: &Expr, chart: &Chart) -> DataType {
    infer_rust_type_with_locals(expr, chart, None)
}

fn infer_rust_type_with_locals(
    expr: &Expr,
    chart: &Chart,
    fn_ctx: Option<&FnCtx>,
) -> DataType {
    match expr {
        Expr::Number(_) => DataType::Float,
        Expr::Int(_) => DataType::Int,
        Expr::Bool(_) => DataType::Bool,
        Expr::Ident(name) => {
            if let Some(dt) = fn_ctx.and_then(|c| c.locals.get(name).map(|(_, dt)| *dt)) {
                return dt;
            }
            chart
                .symbols
                .iter()
                .find(|s| s.name == *name)
                .map(|s| s.data_type)
                .unwrap_or(DataType::Float)
        }
        Expr::Index(base, _) => {
            if let Expr::Ident(name) = base.as_ref() {
                chart
                    .symbols
                    .iter()
                    .find(|s| s.name == *name)
                    .map(|s| s.data_type)
                    .unwrap_or(DataType::Float)
            } else {
                DataType::Float
            }
        }
        Expr::Field(base, field) => {
            if let Expr::Ident(name) = base.as_ref() {
                if let Some(edef) = chart.enum_by_name(name) {
                    if edef.variants.iter().any(|(v, _)| v == field) {
                        return DataType::Int;
                    }
                }
                if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                    if let Some(ref sname) = sym.struct_type {
                        if let Some(sdef) = chart.struct_by_name(sname) {
                            if let Some((_, dt)) = sdef.fields.iter().find(|(f, _)| f == field) {
                                return *dt;
                            }
                        }
                    }
                }
            }
            DataType::Float
        }
        Expr::Unary { op, expr } => match op {
            UnOp::Not => DataType::Bool,
            UnOp::Neg => {
                let inner = infer_rust_type_with_locals(expr, chart, fn_ctx);
                if inner == DataType::Bool {
                    DataType::Int
                } else {
                    inner
                }
            }
        },
        Expr::Binary { op, lhs, rhs } => match op {
            BinOp::And
            | BinOp::Or
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge => DataType::Bool,
            BinOp::Mod => DataType::Int,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                let lt = infer_rust_type_with_locals(lhs, chart, fn_ctx);
                let rt = infer_rust_type_with_locals(rhs, chart, fn_ctx);
                if lt == DataType::Float || rt == DataType::Float {
                    DataType::Float
                } else {
                    DataType::Int
                }
            }
        },
        Expr::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "after" | "before" | "at" | "every" | "in" | "enter" | "exit" | "haschanged"
                | "chg" | "discard" | "isvalid" | "has_msg" | "send" | "send_msg" => DataType::Bool,
                "length" => DataType::Int,
                "receive" | "peek" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return m.data_type;
                        }
                    }
                    DataType::Int
                }
                "elapsed" => {
                    let is_tick = args.first().is_some_and(|a| match a {
                        Expr::Ident(u) => {
                            u.eq_ignore_ascii_case("tick") || u.eq_ignore_ascii_case("ticks")
                        }
                        _ => false,
                    });
                    if is_tick {
                        DataType::Int
                    } else {
                        DataType::Float
                    }
                }
                "abs" | "min" | "max" | "clamp" | "sin" | "cos" | "sqrt" | "floor" | "ceil" => {
                    DataType::Float
                }
                _ => {
                    if let Some(f) = chart.functions.iter().find(|f| f.name == *name) {
                        f.return_type
                    } else if chart.truth_tables.iter().any(|t| t.name == *name) {
                        DataType::Int
                    } else {
                        DataType::Float
                    }
                }
            }
        }
    }
}

fn cast_rust_expr(expr_s: String, from: DataType, to: DataType) -> String {
    if from == to {
        return expr_s;
    }
    match (from, to) {
        (DataType::Bool, DataType::Float) => format!("(if {} {{ 1.0f64 }} else {{ 0.0f64 }})", expr_s),
        (_, DataType::Float) => format!("(({}) as f64)", expr_s),
        (DataType::Float, DataType::Int) => format!("(({}).round() as i64)", expr_s),
        (_, DataType::Int) => format!("(({}) as i64)", expr_s),
        (DataType::Int, DataType::Bool) => format!("(({}) != 0)", expr_s),
        (DataType::Float, DataType::Bool) => format!("(({}) != 0.0)", expr_s),
        (DataType::Bool, DataType::Bool) => expr_s,
    }
}

fn cast_c_expr(expr_s: String, from: DataType, to: DataType) -> String {
    match (from, to) {
        (DataType::Float, DataType::Int) => format!("((int64_t)llround((double)({})))", expr_s),
        (_, DataType::Int) => format!("((int64_t)({}))", expr_s),
        (DataType::Bool, DataType::Float) => format!("(({}) ? 1.0 : 0.0)", expr_s),
        (_, DataType::Float) => format!("((double)({}))", expr_s),
        (DataType::Int, DataType::Bool) => format!("(({}) != 0)", expr_s),
        (DataType::Float, DataType::Bool) => format!("(({}) != 0.0)", expr_s),
        (DataType::Bool, DataType::Bool) => format!("((bool)({}))", expr_s),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TemporalUnit {
    Tick,
    Sec,
    Event(usize),
    UndeclaredEvent,
}

fn classify_temporal_unit(args: &[Expr], chart: &Chart) -> TemporalUnit {
    let unit = args.get(1).and_then(|a| match a {
        Expr::Ident(u) => Some(u.as_str()),
        _ => None,
    });
    match unit {
        Some(u) if matches!(u.to_ascii_lowercase().as_str(), "sec" | "s" | "secs") => {
            TemporalUnit::Sec
        }
        Some(u) if matches!(u.to_ascii_lowercase().as_str(), "tick" | "ticks") => {
            TemporalUnit::Tick
        }
        Some(u) => {
            if let Some(ei) = chart
                .events
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(u))
            {
                TemporalUnit::Event(ei)
            } else {
                TemporalUnit::UndeclaredEvent
            }
        }
        None => TemporalUnit::Tick,
    }
}

fn fmt_expr_rust(
    expr: &Expr,
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
) -> String {
    fmt_expr_rust_impl(expr, chart, meta, ctx_idx, has_event, None)
}

fn fmt_expr_rust_impl(
    expr: &Expr,
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    fn_ctx: Option<&FnCtx>,
) -> String {
    let idx = ctx_idx.unwrap_or(0);
    match expr {
        Expr::Number(n) => format!("{:.4}f64", n),
        Expr::Int(i) => format!("{}", i),
        Expr::Bool(b) => format!("{}", b),
        Expr::Ident(name) => {
            if let Some((ident, _)) = fn_ctx.and_then(|c| c.locals.get(name)) {
                ident.clone()
            } else if chart.symbols.iter().any(|s| s.name == *name) {
                format!("self.{}", meta.sym_field(name))
            } else {
                "0.0".to_string()
            }
        }
        Expr::Index(base, idx_expr) => {
            if let Expr::Ident(name) = base.as_ref() {
                if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                    if let Some(len) = sym.array_len {
                        if len == 0 {
                            return fmt_val(sym.data_type.default_value(), sym.data_type);
                        }
                        let it = infer_rust_type_with_locals(idx_expr, chart, fn_ctx);
                        let is = fmt_expr_rust_impl(idx_expr, chart, meta, ctx_idx, has_event, fn_ctx);
                        let i64_s = cast_rust_expr(is, it, DataType::Int);
                        return format!(
                            "self.{}[(({}).clamp(0, {})) as usize]",
                            meta.sym_field(name),
                            i64_s,
                            (len - 1) as i64
                        );
                    }
                }
            }
            "0.0".to_string()
        }
        Expr::Field(base, field) => {
            if let Expr::Ident(name) = base.as_ref() {
                if let Some(edef) = chart.enum_by_name(name) {
                    if edef.variants.iter().any(|(v, _)| v == field) {
                        return format!(
                            "({}{}::{} as i64)",
                            meta.cname,
                            meta.enum_type(&edef.name),
                            sanitize_ident(field)
                        );
                    }
                }
                if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                    if let Some(ref sname) = sym.struct_type {
                        if let Some(sdef) = chart.struct_by_name(sname) {
                            if sdef.fields.iter().any(|(f, _)| f == field) {
                                return format!(
                                    "self.{}.{}",
                                    meta.sym_field(name),
                                    sanitize_ident(field)
                                );
                            }
                        }
                    }
                }
            }
            "0.0".to_string()
        }
        Expr::Unary { op, expr } => {
            let inner_t = infer_rust_type_with_locals(expr, chart, fn_ctx);
            let inner_s = fmt_expr_rust_impl(expr, chart, meta, ctx_idx, has_event, fn_ctx);
            match op {
                UnOp::Neg => {
                    let s = if inner_t == DataType::Bool {
                        cast_rust_expr(inner_s, inner_t, DataType::Int)
                    } else {
                        inner_s
                    };
                    format!("(-{})", s)
                }
                UnOp::Not => {
                    let s = cast_rust_expr(inner_s, inner_t, DataType::Bool);
                    format!("(!{})", s)
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lt = infer_rust_type_with_locals(lhs, chart, fn_ctx);
            let rt = infer_rust_type_with_locals(rhs, chart, fn_ctx);
            let ls = fmt_expr_rust_impl(lhs, chart, meta, ctx_idx, has_event, fn_ctx);
            let rs = fmt_expr_rust_impl(rhs, chart, meta, ctx_idx, has_event, fn_ctx);
            let op_str = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "%",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
            };
            match op {
                BinOp::And | BinOp::Or => {
                    let l = cast_rust_expr(ls, lt, DataType::Bool);
                    let r = cast_rust_expr(rs, rt, DataType::Bool);
                    format!("({} {} {})", l, op_str, r)
                }
                BinOp::Mod => {
                    let l = cast_rust_expr(ls, lt, DataType::Int);
                    let r = cast_rust_expr(rs, rt, DataType::Int);
                    format!(
                        "({{ let _l = {}; let _r = {}; if _r == 0 {{ 0 }} else {{ _l.checked_rem(_r).unwrap_or(0) }} }})",
                        l, r
                    )
                }
                BinOp::Div => {
                    if lt == DataType::Float || rt == DataType::Float {
                        let l = cast_rust_expr(ls, lt, DataType::Float);
                        let r = cast_rust_expr(rs, rt, DataType::Float);
                        format!(
                            "({{ let _l = {}; let _r = {}; if _r.abs() < 1e-12 {{ 0.0 }} else {{ _l / _r }} }})",
                            l, r
                        )
                    } else {
                        let l = cast_rust_expr(ls, lt, DataType::Int);
                        let r = cast_rust_expr(rs, rt, DataType::Int);
                        format!(
                            "({{ let _l = {}; let _r = {}; if _r == 0 {{ 0 }} else {{ _l.checked_div(_r).unwrap_or(0) }} }})",
                            l, r
                        )
                    }
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    if lt == DataType::Float || rt == DataType::Float {
                        let l = cast_rust_expr(ls, lt, DataType::Float);
                        let r = cast_rust_expr(rs, rt, DataType::Float);
                        format!("({} {} {})", l, op_str, r)
                    } else {
                        let l = cast_rust_expr(ls, lt, DataType::Int);
                        let r = cast_rust_expr(rs, rt, DataType::Int);
                        format!("({} {} {})", l, op_str, r)
                    }
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if lt == rt {
                        format!("({} {} {})", ls, op_str, rs)
                    } else if lt == DataType::Float || rt == DataType::Float {
                        let l = cast_rust_expr(ls, lt, DataType::Float);
                        let r = cast_rust_expr(rs, rt, DataType::Float);
                        format!("({} {} {})", l, op_str, r)
                    } else {
                        let l = cast_rust_expr(ls, lt, DataType::Int);
                        let r = cast_rust_expr(rs, rt, DataType::Int);
                        format!("({} {} {})", l, op_str, r)
                    }
                }
            }
        }
        Expr::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            let unit = classify_temporal_unit(args, chart);
            let is_sec = unit == TemporalUnit::Sec;
            match lower.as_str() {
                "after" => {
                    let n = args
                        .first()
                        .map(|a| {
                            let t = infer_rust_type_with_locals(a, chart, fn_ctx);
                            let s = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                            if is_sec {
                                cast_rust_expr(s, t, DataType::Float)
                            } else {
                                cast_rust_expr(s, t, DataType::Int)
                            }
                        })
                        .unwrap_or_else(|| if is_sec { "0.0".into() } else { "0".into() });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!("(self.elapsed[{}] >= {} - 1e-9)", idx, n),
                            TemporalUnit::Tick => format!(
                                "({{ let _n = ({}); _n <= 0 || self.ticks[{i}] >= (_n as u64) }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Event(ei) => {
                                format!(
                                    "({{ let _n = ({}); _n <= 0 || self.event_counts[{i}][{ei}] >= (_n as u64) }})",
                                    n,
                                    i = idx,
                                    ei = ei
                                )
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "before" => {
                    let n = args
                        .first()
                        .map(|a| {
                            let t = infer_rust_type_with_locals(a, chart, fn_ctx);
                            let s = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                            if is_sec {
                                cast_rust_expr(s, t, DataType::Float)
                            } else {
                                cast_rust_expr(s, t, DataType::Int)
                            }
                        })
                        .unwrap_or_else(|| if is_sec { "0.0".into() } else { "0".into() });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!("(self.elapsed[{}] < {} - 1e-9)", idx, n),
                            TemporalUnit::Tick => format!(
                                "({{ let _n = ({}); _n > 0 && self.ticks[{i}] < (_n as u64) }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Event(ei) => {
                                format!(
                                    "({{ let _n = ({}); _n > 0 && self.event_counts[{i}][{ei}] < (_n as u64) }})",
                                    n,
                                    i = idx,
                                    ei = ei
                                )
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "at" => {
                    let n = args
                        .first()
                        .map(|a| {
                            let t = infer_rust_type_with_locals(a, chart, fn_ctx);
                            let s = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                            if is_sec {
                                cast_rust_expr(s, t, DataType::Float)
                            } else {
                                cast_rust_expr(s, t, DataType::Int)
                            }
                        })
                        .unwrap_or_else(|| if is_sec { "0.0".into() } else { "0".into() });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!(
                                "({{ let _t = {} - 1e-9; self.elapsed[{i}] >= _t && (self.elapsed[{i}] - self.dt) < _t }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Tick => format!(
                                "({{ let _n = ({}); _n >= 0 && self.ticks[{i}] == (_n as u64) }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Event(ei) => {
                                if has_event {
                                    format!(
                                        "(event == Some({}Event::{}) && {{ let _n = ({}); _n >= 0 && self.event_counts[{i}][{ei}] == (_n as u64) }})",
                                        meta.cname,
                                        sanitize_ident(&chart.events[ei].name),
                                        n,
                                        i = idx,
                                        ei = ei
                                    )
                                } else {
                                    "false".to_string()
                                }
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "every" => {
                    let n = args
                        .first()
                        .map(|a| {
                            let t = infer_rust_type_with_locals(a, chart, fn_ctx);
                            let s = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                            if is_sec {
                                cast_rust_expr(s, t, DataType::Float)
                            } else {
                                cast_rust_expr(s, t, DataType::Int)
                            }
                        })
                        .unwrap_or_else(|| if is_sec { "0.0".into() } else { "0".into() });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!(
                                "({{ let _t = {}; _t > 0.0 && self.elapsed[{i}] > 1e-9 && ((self.elapsed[{i}] / _t + 1e-9).floor() > (((self.elapsed[{i}] - self.dt).max(0.0)) / _t + 1e-9).floor()) }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Tick => format!(
                                "({{ let _n = ({}); _n > 0 && {{ let _u = _n as u64; self.ticks[{i}] > 0 && self.ticks[{i}] % _u == 0 }} }})",
                                n,
                                i = idx
                            ),
                            TemporalUnit::Event(ei) => {
                                if has_event {
                                    format!(
                                        "(event == Some({}Event::{}) && {{ let _n = ({}); _n > 0 && {{ let _u = _n as u64; self.event_counts[{i}][{ei}] > 0 && self.event_counts[{i}][{ei}] % _u == 0 }} }})",
                                        meta.cname,
                                        sanitize_ident(&chart.events[ei].name),
                                        n,
                                        i = idx,
                                        ei = ei
                                    )
                                } else {
                                    "false".to_string()
                                }
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "elapsed" => {
                    let is_tick = args.first().is_some_and(|a| match a {
                        Expr::Ident(u) => {
                            u.eq_ignore_ascii_case("tick") || u.eq_ignore_ascii_case("ticks")
                        }
                        _ => false,
                    });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        if is_tick {
                            "0i64".to_string()
                        } else {
                            "0.0".to_string()
                        }
                    } else if is_tick {
                        format!("(self.ticks[{}] as i64)", idx)
                    } else {
                        format!("self.elapsed[{}]", idx)
                    }
                }
                "in" => {
                    let sname = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(sn) = sname {
                        let matches: Vec<String> = chart
                            .states
                            .iter()
                            .filter(|s| s.name == sn)
                            .map(|s| format!("self.active[{}]", meta.idx(s.id)))
                            .collect();
                        if matches.is_empty() {
                            "false".to_string()
                        } else if matches.len() == 1 {
                            matches[0].clone()
                        } else {
                            format!("({})", matches.join(" || "))
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "enter" | "exit" => {
                    let field = if lower == "enter" { "entered" } else { "exited" };
                    let sname = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(sn) = sname {
                        let matches: Vec<String> = chart
                            .states
                            .iter()
                            .filter(|s| s.name == sn)
                            .map(|s| format!("self.{}[{}]", field, meta.idx(s.id)))
                            .collect();
                        if matches.is_empty() {
                            "false".to_string()
                        } else if matches.len() == 1 {
                            matches[0].clone()
                        } else {
                            format!("({})", matches.join(" || "))
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "haschanged" | "chg" => {
                    let var = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(v) = var {
                        if chart.symbols.iter().any(|s| s.name == v) {
                            let sv = meta.sym_field(v);
                            format!("(self.{} != self.prev_{})", sv, sv)
                        } else {
                            "false".to_string()
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "abs" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).abs()", a)
                }
                "min" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    let b = fmt_arg_f64_rust_impl(args.get(1), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).min({})", a, b)
                }
                "max" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    let b = fmt_arg_f64_rust_impl(args.get(1), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).max({})", a, b)
                }
                "clamp" => {
                    let v = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    let lo = fmt_arg_f64_rust_impl(args.get(1), chart, meta, ctx_idx, has_event, fn_ctx);
                    let hi = fmt_arg_f64_rust_impl(args.get(2), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).clamp({}, {})", v, lo, hi)
                }
                "sin" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).sin()", a)
                }
                "cos" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).cos()", a)
                }
                "sqrt" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).max(0.0).sqrt()", a)
                }
                "floor" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).floor()", a)
                }
                "ceil" => {
                    let a = fmt_arg_f64_rust_impl(args.first(), chart, meta, ctx_idx, has_event, fn_ctx);
                    format!("({}).ceil()", a)
                }
                "send" | "send_msg" => {
                    if args.len() == 2 {
                        if let Some(Expr::Ident(mname)) = args.first() {
                            if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                                let vt = infer_rust_type_with_locals(&args[1], chart, fn_ctx);
                                let vs = fmt_expr_rust_impl(&args[1], chart, meta, ctx_idx, has_event, fn_ctx);
                                let vc = cast_rust_expr(vs, vt, m.data_type);
                                return format!("{{ self.send_msg_{}({}); true }}", sanitize_ident(&m.name), vc);
                            }
                        }
                    }
                    "false".to_string()
                }
                "receive" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("self.receive_{}()", sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "peek" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("self.peek_{}()", sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "discard" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("self.discard_{}()", sanitize_ident(&m.name));
                        }
                    }
                    "false".to_string()
                }
                "length" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("self.length_{}()", sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "isvalid" | "has_msg" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("self.has_msg_{}()", sanitize_ident(&m.name));
                        }
                    }
                    "false".to_string()
                }
                _ => {
                    if let Some(f) = chart.functions.iter().find(|f| f.name == *name) {
                        let f_args: Vec<String> = f
                            .params
                            .iter()
                            .enumerate()
                            .map(|(i, (_, ptype))| {
                                if let Some(a) = args.get(i) {
                                    let at = infer_rust_type_with_locals(a, chart, fn_ctx);
                                    let as_ = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                                    cast_rust_expr(as_, at, *ptype)
                                } else {
                                    fmt_val(ptype.default_value(), *ptype)
                                }
                            })
                            .collect();
                        format!("self.fn_{}({})", sanitize_ident(&f.name), f_args.join(", "))
                    } else if chart.truth_tables.iter().any(|t| t.name == *name) {
                        format!("{{ self.{}(); 0i64 }}", sanitize_ident(name))
                    } else {
                        "0.0".to_string()
                    }
                }
            }
        }
    }
}

fn fmt_arg_f64_rust_impl(
    arg: Option<&Expr>,
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    fn_ctx: Option<&FnCtx>,
) -> String {
    match arg {
        Some(a) => {
            let t = infer_rust_type_with_locals(a, chart, fn_ctx);
            let s = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
            cast_rust_expr(s, t, DataType::Float)
        }
        None => "0.0".to_string(),
    }
}

fn emit_rust_assign(
    out: &mut String,
    lhs: &str,
    dt: DataType,
    op: AssignOp,
    rhs_cast: &str,
    indent: &str,
) {
    if dt == DataType::Bool && !matches!(op, AssignOp::Set) {
        return;
    }
    if matches!(op, AssignOp::DivSet) {
        match dt {
            DataType::Float => {
                let _ = writeln!(
                    out,
                    "{}{{ let _d = {}; if _d.abs() < 1e-12 {{ {} = 0.0; }} else {{ {} /= _d; }} }}",
                    indent, rhs_cast, lhs, lhs
                );
            }
            DataType::Int => {
                let _ = writeln!(
                    out,
                    "{}{{ let _d = {}; if _d == 0 {{ {} = 0; }} else {{ {} = {}.checked_div(_d).unwrap_or(0); }} }}",
                    indent, rhs_cast, lhs, lhs, lhs
                );
            }
            DataType::Bool => {}
        }
        return;
    }
    let op_s = match op {
        AssignOp::Set => "=",
        AssignOp::AddSet => "+=",
        AssignOp::SubSet => "-=",
        AssignOp::MulSet => "*=",
        AssignOp::DivSet => unreachable!(),
    };
    let _ = writeln!(out, "{}{} {} {};", indent, lhs, op_s, rhs_cast);
}

fn fmt_stmts_rust(
    stmts: &[Stmt],
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    indent: &str,
) -> String {
    fmt_stmts_rust_impl(stmts, chart, meta, ctx_idx, has_event, indent, None, false)
}

fn fmt_stmts_rust_impl(
    stmts: &[Stmt],
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    indent: &str,
    fn_ctx: Option<&FnCtx>,
    in_function: bool,
) -> String {
    let mut out = String::new();
    for s in stmts {
        match s {
            Stmt::Assign { target, op, expr } => {
                let (lhs, dt) = if let Some((ident, ldt)) = fn_ctx.and_then(|c| c.locals.get(target)) {
                    (ident.clone(), *ldt)
                } else if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *target) {
                    (format!("self.{}", meta.sym_field(target)), sym.data_type)
                } else {
                    let _ = writeln!(out, "{}// unknown symbol: {}", indent, target);
                    continue;
                };
                let rhs_t = infer_rust_type_with_locals(expr, chart, fn_ctx);
                let rhs_s = fmt_expr_rust_impl(expr, chart, meta, ctx_idx, has_event, fn_ctx);
                let rhs_cast = cast_rust_expr(rhs_s, rhs_t, dt);
                emit_rust_assign(&mut out, &lhs, dt, *op, &rhs_cast, indent);
            }
            Stmt::IndexAssign {
                name,
                index,
                op,
                value,
            } => {
                let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *name) else {
                    let _ = writeln!(out, "{}// unknown array: {}", indent, name);
                    continue;
                };
                let Some(len) = sym.array_len else {
                    continue;
                };
                if len == 0 {
                    continue;
                }
                let it = infer_rust_type_with_locals(index, chart, fn_ctx);
                let is = fmt_expr_rust_impl(index, chart, meta, ctx_idx, has_event, fn_ctx);
                let i64_s = cast_rust_expr(is, it, DataType::Int);
                let vt = infer_rust_type_with_locals(value, chart, fn_ctx);
                let vs = fmt_expr_rust_impl(value, chart, meta, ctx_idx, has_event, fn_ctx);
                let vc = cast_rust_expr(vs, vt, sym.data_type);
                let field = meta.sym_field(name);
                let _ = writeln!(
                    out,
                    "{}{{ let _i = (({}).clamp(0, {})) as usize;",
                    indent,
                    i64_s,
                    (len - 1) as i64
                );
                let lhs = format!("self.{}[_i]", field);
                let inner_indent = format!("{}    ", indent);
                emit_rust_assign(&mut out, &lhs, sym.data_type, *op, &vc, &inner_indent);
                let _ = writeln!(out, "{}}}", indent);
            }
            Stmt::FieldAssign {
                target,
                field,
                op,
                value,
            } => {
                let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *target) else {
                    let _ = writeln!(out, "{}// unknown struct: {}", indent, target);
                    continue;
                };
                let Some(ref sname) = sym.struct_type else {
                    continue;
                };
                let Some(sdef) = chart.struct_by_name(sname) else {
                    continue;
                };
                let Some((_, fdt)) = sdef.fields.iter().find(|(fnm, _)| fnm == field) else {
                    continue;
                };
                let vt = infer_rust_type_with_locals(value, chart, fn_ctx);
                let vs = fmt_expr_rust_impl(value, chart, meta, ctx_idx, has_event, fn_ctx);
                let vc = cast_rust_expr(vs, vt, *fdt);
                let lhs = format!("self.{}.{}", meta.sym_field(target), sanitize_ident(field));
                emit_rust_assign(&mut out, &lhs, *fdt, *op, &vc, indent);
            }
            Stmt::Inc(t) => {
                let (lhs, dt) = if let Some((ident, ldt)) = fn_ctx.and_then(|c| c.locals.get(t)) {
                    (ident.clone(), *ldt)
                } else if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *t) {
                    (format!("self.{}", meta.sym_field(t)), sym.data_type)
                } else {
                    continue;
                };
                match dt {
                    DataType::Float => {
                        let _ = writeln!(out, "{}{} += 1.0;", indent, lhs);
                    }
                    DataType::Int => {
                        let _ = writeln!(out, "{}{} += 1;", indent, lhs);
                    }
                    DataType::Bool => {}
                }
            }
            Stmt::Dec(t) => {
                let (lhs, dt) = if let Some((ident, ldt)) = fn_ctx.and_then(|c| c.locals.get(t)) {
                    (ident.clone(), *ldt)
                } else if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *t) {
                    (format!("self.{}", meta.sym_field(t)), sym.data_type)
                } else {
                    continue;
                };
                match dt {
                    DataType::Float => {
                        let _ = writeln!(out, "{}{} -= 1.0;", indent, lhs);
                    }
                    DataType::Int => {
                        let _ = writeln!(out, "{}{} -= 1;", indent, lhs);
                    }
                    DataType::Bool => {}
                }
            }
            Stmt::Call { name, args } => {
                let lower = name.to_ascii_lowercase();
                if matches!(lower.as_str(), "send" | "send_msg") {
                    if args.len() == 2 {
                        if let Some(Expr::Ident(mname)) = args.first() {
                            if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                                let vt = infer_rust_type_with_locals(&args[1], chart, fn_ctx);
                                let vs = fmt_expr_rust_impl(&args[1], chart, meta, ctx_idx, has_event, fn_ctx);
                                let vc = cast_rust_expr(vs, vt, m.data_type);
                                let _ = writeln!(
                                    out,
                                    "{}self.send_msg_{}({});",
                                    indent,
                                    sanitize_ident(&m.name),
                                    vc
                                );
                                continue;
                            }
                        }
                    }
                    if lower == "send" {
                        if let Some(Expr::Ident(ev)) = args.first() {
                            if chart.events.iter().any(|e| e.name == *ev) {
                                let target_expr = match args.get(1) {
                                    Some(Expr::Ident(tname)) => chart
                                        .states
                                        .iter()
                                        .find(|s| s.name == *tname)
                                        .map(|s| format!("Some({}State::{})", meta.cname, meta.r_variant(s.id)))
                                        .unwrap_or_else(|| "None".to_string()),
                                    _ => "None".to_string(),
                                };
                                let _ = writeln!(
                                    out,
                                    "{}if self.pending_events.len() < 16 {{ self.pending_events.push(({}Event::{}, {})); }}",
                                    indent,
                                    meta.cname,
                                    sanitize_ident(ev),
                                    target_expr
                                );
                            }
                        }
                    }
                } else if lower == "receive" {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            let _ = writeln!(out, "{}let _ = self.receive_{}();", indent, sanitize_ident(&m.name));
                        }
                    }
                } else if lower == "discard" {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            let _ = writeln!(out, "{}let _ = self.discard_{}();", indent, sanitize_ident(&m.name));
                        }
                    }
                } else if let Some(f) = chart.functions.iter().find(|f| f.name == *name) {
                    let f_args: Vec<String> = f
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, (_, ptype))| {
                            if let Some(a) = args.get(i) {
                                let at = infer_rust_type_with_locals(a, chart, fn_ctx);
                                let as_ = fmt_expr_rust_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                                cast_rust_expr(as_, at, *ptype)
                            } else {
                                fmt_val(ptype.default_value(), *ptype)
                            }
                        })
                        .collect();
                    let _ = writeln!(
                        out,
                        "{}let _ = self.fn_{}({});",
                        indent,
                        sanitize_ident(&f.name),
                        f_args.join(", ")
                    );
                } else if chart.truth_tables.iter().any(|t| t.name == *name) {
                    let _ = writeln!(out, "{}self.{}();", indent, sanitize_ident(name));
                }
            }
            Stmt::Return(opt_expr) => {
                if in_function {
                    let ret_dt = fn_ctx.map(|c| c.return_type).unwrap_or(DataType::Float);
                    if let Some(e) = opt_expr {
                        let et = infer_rust_type_with_locals(e, chart, fn_ctx);
                        let es = fmt_expr_rust_impl(e, chart, meta, ctx_idx, has_event, fn_ctx);
                        let ec = cast_rust_expr(es, et, ret_dt);
                        let _ = writeln!(out, "{}return {};", indent, ec);
                    } else {
                        let _ = writeln!(out, "{}return result;", indent);
                    }
                } else {
                    let _ = writeln!(out, "{}// return;", indent);
                }
            }
        }
    }
    out
}

fn fmt_expr_c(
    expr: &Expr,
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
) -> String {
    fmt_expr_c_impl(expr, chart, meta, ctx_idx, has_event, None)
}

fn fmt_expr_c_impl(
    expr: &Expr,
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    fn_ctx: Option<&FnCtx>,
) -> String {
    let idx = ctx_idx.unwrap_or(0);
    let fmt_sub = |e: &Expr| fmt_expr_c_impl(e, chart, meta, ctx_idx, has_event, fn_ctx);
    match expr {
        Expr::Number(n) => format!("{:.4}", n),
        Expr::Int(i) => format!("{}", i),
        Expr::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Expr::Ident(name) => {
            if let Some((ident, _)) = fn_ctx.and_then(|c| c.locals.get(name)) {
                ident.clone()
            } else if chart.symbols.iter().any(|s| s.name == *name) {
                format!("self->{}", meta.sym_field(name))
            } else {
                "0.0".to_string()
            }
        }
        Expr::Index(base, idx_expr) => {
            if let Expr::Ident(name) = base.as_ref() {
                if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                    if let Some(len) = sym.array_len {
                        if len == 0 {
                            return fmt_val(sym.data_type.default_value(), sym.data_type);
                        }
                        let is = fmt_sub(idx_expr);
                        return format!(
                            "self->{}[{}_clamp_idx((int64_t)({}), {})]",
                            meta.sym_field(name),
                            meta.cname,
                            is,
                            len as i64
                        );
                    }
                }
            }
            "0.0".to_string()
        }
        Expr::Field(base, field) => {
            if let Expr::Ident(name) = base.as_ref() {
                if let Some(edef) = chart.enum_by_name(name) {
                    if edef.variants.iter().any(|(v, _)| v == field) {
                        return format!(
                            "{}_{}_{}",
                            meta.cname,
                            meta.enum_type(&edef.name).to_uppercase(),
                            sanitize_ident(field).to_uppercase()
                        );
                    }
                }
                if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                    if let Some(ref sname) = sym.struct_type {
                        if let Some(sdef) = chart.struct_by_name(sname) {
                            if sdef.fields.iter().any(|(f, _)| f == field) {
                                return format!(
                                    "self->{}.{}",
                                    meta.sym_field(name),
                                    sanitize_ident(field)
                                );
                            }
                        }
                    }
                }
            }
            "0.0".to_string()
        }
        Expr::Unary { op, expr } => match op {
            UnOp::Neg => format!("(-{})", fmt_sub(expr)),
            UnOp::Not => format!("(!{})", fmt_sub(expr)),
        },
        Expr::Binary { op, lhs, rhs } => {
            let op_str = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "%",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
            };
            let ls = fmt_sub(lhs);
            let rs = fmt_sub(rhs);
            match op {
                BinOp::Div => format!(
                    "(fabs((double)({rs})) < 1e-12 ? 0.0 : ((double)({ls}) / (double)({rs})))",
                    ls = ls,
                    rs = rs
                ),
                BinOp::Mod => format!(
                    "((int64_t)({rs}) == 0 ? (int64_t)0 : ((int64_t)({ls}) % (int64_t)({rs})))",
                    ls = ls,
                    rs = rs
                ),
                _ => format!("({} {} {})", ls, op_str, rs),
            }
        }
        Expr::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            let unit = classify_temporal_unit(args, chart);
            match lower.as_str() {
                "after" => {
                    let n = args
                        .first()
                        .map(fmt_sub)
                        .unwrap_or_else(|| "0".into());
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => {
                                format!("(self->elapsed[{}] >= (double)({}) - 1e-9)", idx, n)
                            }
                            TemporalUnit::Tick => {
                                format!(
                                    "((double)({n}) <= 0.0 || self->ticks[{i}] >= (uint64_t)({n}))",
                                    i = idx,
                                    n = n
                                )
                            }
                            TemporalUnit::Event(ei) => {
                                format!(
                                    "((double)({n}) <= 0.0 || self->event_counts[{i}][{ei}] >= (uint64_t)({n}))",
                                    i = idx,
                                    ei = ei,
                                    n = n
                                )
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "before" => {
                    let n = args
                        .first()
                        .map(fmt_sub)
                        .unwrap_or_else(|| "0".into());
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => {
                                format!("(self->elapsed[{}] < (double)({}) - 1e-9)", idx, n)
                            }
                            TemporalUnit::Tick => {
                                format!(
                                    "((double)({n}) > 0.0 && self->ticks[{i}] < (uint64_t)({n}))",
                                    i = idx,
                                    n = n
                                )
                            }
                            TemporalUnit::Event(ei) => {
                                format!(
                                    "((double)({n}) > 0.0 && self->event_counts[{i}][{ei}] < (uint64_t)({n}))",
                                    i = idx,
                                    ei = ei,
                                    n = n
                                )
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "at" => {
                    let n = args
                        .first()
                        .map(fmt_sub)
                        .unwrap_or_else(|| "0".into());
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!(
                                "(self->elapsed[{i}] >= (double)({n}) - 1e-9 && (self->elapsed[{i}] - self->dt) < (double)({n}) - 1e-9)",
                                i = idx,
                                n = n
                            ),
                            TemporalUnit::Tick => {
                                format!(
                                    "((double)({n}) >= 0.0 && self->ticks[{i}] == (uint64_t)({n}))",
                                    i = idx,
                                    n = n
                                )
                            }
                            TemporalUnit::Event(ei) => {
                                if has_event {
                                    format!(
                                        "(event == {}_EVENT_{} && (double)({n}) >= 0.0 && self->event_counts[{i}][{ei}] == (uint64_t)({n}))",
                                        meta.cname,
                                        sanitize_ident(&chart.events[ei].name).to_uppercase(),
                                        i = idx,
                                        ei = ei,
                                        n = n
                                    )
                                } else {
                                    "false".to_string()
                                }
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "every" => {
                    let n = args
                        .first()
                        .map(fmt_sub)
                        .unwrap_or_else(|| "0".into());
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        "false".to_string()
                    } else {
                        match unit {
                            TemporalUnit::Sec => format!(
                                "((double)({n}) > 0.0 && self->elapsed[{i}] > 1e-9 && floor(self->elapsed[{i}] / (double)({n}) + 1e-9) > floor(fmax(self->elapsed[{i}] - self->dt, 0.0) / (double)({n}) + 1e-9))",
                                n = n,
                                i = idx
                            ),
                            TemporalUnit::Tick => format!(
                                "((double)({n}) > 0.0 && (uint64_t)({n}) > 0 && self->ticks[{i}] > 0 && self->ticks[{i}] % (uint64_t)({n}) == 0)",
                                n = n,
                                i = idx
                            ),
                            TemporalUnit::Event(ei) => {
                                if has_event {
                                    format!(
                                        "(event == {}_EVENT_{} && (double)({n}) > 0.0 && (uint64_t)({n}) > 0 && self->event_counts[{i}][{ei}] > 0 && self->event_counts[{i}][{ei}] % (uint64_t)({n}) == 0)",
                                        meta.cname,
                                        sanitize_ident(&chart.events[ei].name).to_uppercase(),
                                        n = n,
                                        i = idx,
                                        ei = ei
                                    )
                                } else {
                                    "false".to_string()
                                }
                            }
                            TemporalUnit::UndeclaredEvent => "false".to_string(),
                        }
                    }
                }
                "elapsed" => {
                    let is_tick = args.first().is_some_and(|a| match a {
                        Expr::Ident(u) => {
                            u.eq_ignore_ascii_case("tick") || u.eq_ignore_ascii_case("ticks")
                        }
                        _ => false,
                    });
                    if ctx_idx.is_none() || chart.states.is_empty() {
                        if is_tick {
                            "0".to_string()
                        } else {
                            "0.0".to_string()
                        }
                    } else if is_tick {
                        format!("((int64_t)self->ticks[{}])", idx)
                    } else {
                        format!("self->elapsed[{}]", idx)
                    }
                }
                "in" => {
                    let sname = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(sn) = sname {
                        let matches: Vec<String> = chart
                            .states
                            .iter()
                            .filter(|s| s.name == sn)
                            .map(|s| format!("self->active[{}]", meta.idx(s.id)))
                            .collect();
                        if matches.is_empty() {
                            "false".to_string()
                        } else if matches.len() == 1 {
                            matches[0].clone()
                        } else {
                            format!("({})", matches.join(" || "))
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "enter" | "exit" => {
                    let field = if lower == "enter" { "entered" } else { "exited" };
                    let sname = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(sn) = sname {
                        let matches: Vec<String> = chart
                            .states
                            .iter()
                            .filter(|s| s.name == sn)
                            .map(|s| format!("self->{}[{}]", field, meta.idx(s.id)))
                            .collect();
                        if matches.is_empty() {
                            "false".to_string()
                        } else if matches.len() == 1 {
                            matches[0].clone()
                        } else {
                            format!("({})", matches.join(" || "))
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "haschanged" | "chg" => {
                    let var = args.first().and_then(|a| match a {
                        Expr::Ident(s) => Some(s.as_str()),
                        _ => None,
                    });
                    if let Some(v) = var {
                        if chart.symbols.iter().any(|s| s.name == v) {
                            let sv = meta.sym_field(v);
                            format!("(self->{} != self->prev_{})", sv, sv)
                        } else {
                            "false".to_string()
                        }
                    } else {
                        "false".to_string()
                    }
                }
                "abs" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("fabs((double)({}))", a)
                }
                "min" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    let b = args.get(1).map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("fmin((double)({}), (double)({}))", a, b)
                }
                "max" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    let b = args.get(1).map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("fmax((double)({}), (double)({}))", a, b)
                }
                "clamp" => {
                    let v = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    let lo = args.get(1).map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    let hi = args.get(2).map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("fmin(fmax((double)({}), (double)({})), (double)({}))", v, lo, hi)
                }
                "sin" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("sin((double)({}))", a)
                }
                "cos" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("cos((double)({}))", a)
                }
                "sqrt" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("sqrt(fmax((double)({}), 0.0))", a)
                }
                "floor" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("floor((double)({}))", a)
                }
                "ceil" => {
                    let a = args.first().map(fmt_sub).unwrap_or_else(|| "0.0".into());
                    format!("ceil((double)({}))", a)
                }
                "send" | "send_msg" => {
                    if args.len() == 2 {
                        if let Some(Expr::Ident(mname)) = args.first() {
                            if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                                let vt = infer_rust_type_with_locals(&args[1], chart, fn_ctx);
                                let vs = fmt_sub(&args[1]);
                                let vc = cast_c_expr(vs, vt, m.data_type);
                                return format!(
                                    "({}_send_msg_{}(self, {}), true)",
                                    meta.cname,
                                    sanitize_ident(&m.name),
                                    vc
                                );
                            }
                        }
                    }
                    "false".to_string()
                }
                "receive" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("{}_receive_{}(self)", meta.cname, sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "peek" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("{}_peek_{}(self)", meta.cname, sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "discard" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("{}_discard_{}(self)", meta.cname, sanitize_ident(&m.name));
                        }
                    }
                    "false".to_string()
                }
                "length" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("{}_length_{}(self)", meta.cname, sanitize_ident(&m.name));
                        }
                    }
                    "0".to_string()
                }
                "isvalid" | "has_msg" => {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            return format!("{}_has_msg_{}(self)", meta.cname, sanitize_ident(&m.name));
                        }
                    }
                    "false".to_string()
                }
                _ => {
                    if let Some(f) = chart.functions.iter().find(|f| f.name == *name) {
                        let mut c_args = vec!["self".to_string()];
                        for (i, (_, ptype)) in f.params.iter().enumerate() {
                            if let Some(a) = args.get(i) {
                                let at = infer_rust_type_with_locals(a, chart, fn_ctx);
                                c_args.push(cast_c_expr(fmt_sub(a), at, *ptype));
                            } else {
                                c_args.push(fmt_val(ptype.default_value(), *ptype));
                            }
                        }
                        format!("{}_fn_{}({})", meta.cname, sanitize_ident(&f.name), c_args.join(", "))
                    } else if chart.truth_tables.iter().any(|t| t.name == *name) {
                        format!("({}(self), 0)", sanitize_ident(name))
                    } else {
                        "0.0".to_string()
                    }
                }
            }
        }
    }
}

fn emit_c_assign(
    out: &mut String,
    lhs: &str,
    dt: DataType,
    op: AssignOp,
    rhs: &str,
    rhs_dt: DataType,
    indent: &str,
) {
    if dt == DataType::Bool && !matches!(op, AssignOp::Set) {
        return;
    }
    if matches!(op, AssignOp::DivSet) {
        match dt {
            DataType::Float => {
                let _ = writeln!(
                    out,
                    "{}{{ double _d = (double)({}); if (fabs(_d) < 1e-12) {{ {} = 0.0; }} else {{ {} /= _d; }} }}",
                    indent, rhs, lhs, lhs
                );
            }
            DataType::Int => {
                let d_expr = cast_c_expr(rhs.to_string(), rhs_dt, DataType::Int);
                let _ = writeln!(
                    out,
                    "{}{{ int64_t _d = {}; if (_d == 0) {{ {} = 0; }} else {{ {} /= _d; }} }}",
                    indent, d_expr, lhs, lhs
                );
            }
            DataType::Bool => {}
        }
        return;
    }
    let op_s = match op {
        AssignOp::Set => "=",
        AssignOp::AddSet => "+=",
        AssignOp::SubSet => "-=",
        AssignOp::MulSet => "*=",
        AssignOp::DivSet => unreachable!(),
    };
    let rhs_cast = cast_c_expr(rhs.to_string(), rhs_dt, dt);
    let _ = writeln!(out, "{}{} {} {};", indent, lhs, op_s, rhs_cast);
}

fn fmt_stmts_c(
    stmts: &[Stmt],
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    indent: &str,
) -> String {
    fmt_stmts_c_impl(stmts, chart, meta, ctx_idx, has_event, indent, None, false)
}

fn fmt_stmts_c_impl(
    stmts: &[Stmt],
    chart: &Chart,
    meta: &CodegenMeta,
    ctx_idx: Option<usize>,
    has_event: bool,
    indent: &str,
    fn_ctx: Option<&FnCtx>,
    in_function: bool,
) -> String {
    let mut out = String::new();
    for s in stmts {
        match s {
            Stmt::Assign { target, op, expr } => {
                let (lhs, dt) = if let Some((ident, ldt)) = fn_ctx.and_then(|c| c.locals.get(target)) {
                    (ident.clone(), *ldt)
                } else if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *target) {
                    (format!("self->{}", meta.sym_field(target)), sym.data_type)
                } else {
                    let _ = writeln!(out, "{}/* unknown symbol: {} */", indent, target);
                    continue;
                };
                let rhs_dt = infer_rust_type_with_locals(expr, chart, fn_ctx);
                let rhs = fmt_expr_c_impl(expr, chart, meta, ctx_idx, has_event, fn_ctx);
                emit_c_assign(&mut out, &lhs, dt, *op, &rhs, rhs_dt, indent);
            }
            Stmt::IndexAssign {
                name,
                index,
                op,
                value,
            } => {
                let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *name) else {
                    let _ = writeln!(out, "{}/* unknown array: {} */", indent, name);
                    continue;
                };
                let Some(len) = sym.array_len else {
                    continue;
                };
                if len == 0 {
                    continue;
                }
                let it = infer_rust_type_with_locals(index, chart, fn_ctx);
                let is = fmt_expr_c_impl(index, chart, meta, ctx_idx, has_event, fn_ctx);
                let ic = cast_c_expr(is, it, DataType::Int);
                let vt = infer_rust_type_with_locals(value, chart, fn_ctx);
                let vs = fmt_expr_c_impl(value, chart, meta, ctx_idx, has_event, fn_ctx);
                let field = meta.sym_field(name);
                let _ = writeln!(
                    out,
                    "{}{{ int64_t _i = {}_clamp_idx({}, {});",
                    indent,
                    meta.cname,
                    ic,
                    len as i64
                );
                let lhs = format!("self->{}[_i]", field);
                let inner_indent = format!("{}    ", indent);
                emit_c_assign(&mut out, &lhs, sym.data_type, *op, &vs, vt, &inner_indent);
                let _ = writeln!(out, "{}}}", indent);
            }
            Stmt::FieldAssign {
                target,
                field,
                op,
                value,
            } => {
                let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *target) else {
                    let _ = writeln!(out, "{}/* unknown struct: {} */", indent, target);
                    continue;
                };
                let Some(ref sname) = sym.struct_type else {
                    continue;
                };
                let Some(sdef) = chart.struct_by_name(sname) else {
                    continue;
                };
                let Some((_, fdt)) = sdef.fields.iter().find(|(fnm, _)| fnm == field) else {
                    continue;
                };
                let vt = infer_rust_type_with_locals(value, chart, fn_ctx);
                let vs = fmt_expr_c_impl(value, chart, meta, ctx_idx, has_event, fn_ctx);
                let lhs = format!("self->{}.{}", meta.sym_field(target), sanitize_ident(field));
                emit_c_assign(&mut out, &lhs, *fdt, *op, &vs, vt, indent);
            }
            Stmt::Inc(t) => {
                if let Some((ident, _)) = fn_ctx.and_then(|c| c.locals.get(t)) {
                    let _ = writeln!(out, "{}{} += 1;", indent, ident);
                } else if chart.symbols.iter().any(|sym| sym.name == *t) {
                    let _ = writeln!(out, "{}self->{} += 1;", indent, meta.sym_field(t));
                }
            }
            Stmt::Dec(t) => {
                if let Some((ident, _)) = fn_ctx.and_then(|c| c.locals.get(t)) {
                    let _ = writeln!(out, "{}{} -= 1;", indent, ident);
                } else if chart.symbols.iter().any(|sym| sym.name == *t) {
                    let _ = writeln!(out, "{}self->{} -= 1;", indent, meta.sym_field(t));
                }
            }
            Stmt::Call { name, args } => {
                let lower = name.to_ascii_lowercase();
                if matches!(lower.as_str(), "send" | "send_msg") {
                    if args.len() == 2 {
                        if let Some(Expr::Ident(mname)) = args.first() {
                            if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                                let vt = infer_rust_type_with_locals(&args[1], chart, fn_ctx);
                                let vs = fmt_expr_c_impl(&args[1], chart, meta, ctx_idx, has_event, fn_ctx);
                                let vc = cast_c_expr(vs, vt, m.data_type);
                                let _ = writeln!(
                                    out,
                                    "{}{}_send_msg_{}(self, {});",
                                    indent,
                                    meta.cname,
                                    sanitize_ident(&m.name),
                                    vc
                                );
                                continue;
                            }
                        }
                    }
                    if lower == "send" {
                        if let Some(Expr::Ident(ev)) = args.first() {
                            if chart.events.iter().any(|e| e.name == *ev) {
                                let target_c = match args.get(1) {
                                    Some(Expr::Ident(tname)) => chart
                                        .states
                                        .iter()
                                        .find(|s| s.name == *tname)
                                        .map(|s| meta.c_enum(s.id).to_string())
                                        .unwrap_or_else(|| format!("{}_STATE_NONE", meta.cname)),
                                    _ => format!("{}_STATE_NONE", meta.cname),
                                };
                                let _ = writeln!(
                                    out,
                                    "{}if (self->pending_len < 16) {{ uint8_t _slot = (self->pending_head + self->pending_len++) % 16; self->pending_events[_slot].event = {}_EVENT_{}; self->pending_events[_slot].target = {}; }}",
                                    indent,
                                    meta.cname,
                                    sanitize_ident(ev).to_uppercase(),
                                    target_c
                                );
                            }
                        }
                    }
                } else if lower == "receive" {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            let _ = writeln!(
                                out,
                                "{}(void){}_receive_{}(self);",
                                indent,
                                meta.cname,
                                sanitize_ident(&m.name)
                            );
                        }
                    }
                } else if lower == "discard" {
                    if let Some(Expr::Ident(mname)) = args.first() {
                        if let Some(m) = chart.messages.iter().find(|m| m.name == *mname) {
                            let _ = writeln!(
                                out,
                                "{}(void){}_discard_{}(self);",
                                indent,
                                meta.cname,
                                sanitize_ident(&m.name)
                            );
                        }
                    }
                } else if let Some(f) = chart.functions.iter().find(|f| f.name == *name) {
                    let mut c_args = vec!["self".to_string()];
                    for (i, (_, ptype)) in f.params.iter().enumerate() {
                        if let Some(a) = args.get(i) {
                            let at = infer_rust_type_with_locals(a, chart, fn_ctx);
                            let as_ = fmt_expr_c_impl(a, chart, meta, ctx_idx, has_event, fn_ctx);
                            c_args.push(cast_c_expr(as_, at, *ptype));
                        } else {
                            c_args.push(fmt_val(ptype.default_value(), *ptype));
                        }
                    }
                    let _ = writeln!(
                        out,
                        "{}(void){}_fn_{}({});",
                        indent,
                        meta.cname,
                        sanitize_ident(&f.name),
                        c_args.join(", ")
                    );
                } else if chart.truth_tables.iter().any(|t| t.name == *name) {
                    let _ = writeln!(out, "{}{}(self);", indent, sanitize_ident(name));
                }
            }
            Stmt::Return(opt_expr) => {
                if in_function {
                    let ret_dt = fn_ctx.map(|c| c.return_type).unwrap_or(DataType::Float);
                    if let Some(e) = opt_expr {
                        let et = infer_rust_type_with_locals(e, chart, fn_ctx);
                        let es = fmt_expr_c_impl(e, chart, meta, ctx_idx, has_event, fn_ctx);
                        let ec = cast_c_expr(es, et, ret_dt);
                        let _ = writeln!(out, "{}return {};", indent, ec);
                    } else {
                        let _ = writeln!(out, "{}return result;", indent);
                    }
                } else {
                    let _ = writeln!(out, "{}/* return; */", indent);
                }
            }
        }
    }
    out
}

pub fn generate_c(chart: &Chart) -> String {
    let meta = CodegenMeta::new(chart);
    let cname = &meta.cname;
    let n_states = chart.states.len();
    let arr_len = n_states.max(1);
    let n_events = chart.events.len();
    let ev_arr_len = n_events.max(1);

    let mut out = String::new();
    let _ = writeln!(out, "/* Auto-generated C99 StateForge code for {} */", chart.name);
    let _ = writeln!(out, "#include <stdbool.h>");
    let _ = writeln!(out, "#include <stdint.h>");
    let _ = writeln!(out, "#include <math.h>\n");

    // Events enum
    let _ = writeln!(out, "typedef enum {{");
    let _ = writeln!(out, "    {}_EVENT_NONE = 0,", cname);
    for ev in &chart.events {
        let _ = writeln!(
            out,
            "    {}_EVENT_{},",
            cname,
            sanitize_ident(&ev.name).to_uppercase()
        );
    }
    let _ = writeln!(out, "}} {}_Event;\n", cname);

    // States enum
    let _ = writeln!(out, "typedef enum {{");
    let _ = writeln!(out, "    {}_STATE_NONE = 0,", cname);
    for st in &chart.states {
        let _ = writeln!(out, "    {},", meta.c_enum(st.id));
    }
    let _ = writeln!(out, "}} {}_StateId;\n", cname);

    // User-defined enums
    for edef in &chart.enums {
        let ename = meta.enum_type(&edef.name);
        let e_upper = ename.to_uppercase();
        let _ = writeln!(out, "typedef enum {{");
        if edef.variants.is_empty() {
            let _ = writeln!(out, "    {}_{}_NONE = 0,", cname, e_upper);
        } else {
            for (vname, val) in &edef.variants {
                let _ = writeln!(
                    out,
                    "    {}_{}_{} = {},",
                    cname,
                    e_upper,
                    sanitize_ident(vname).to_uppercase(),
                    val
                );
            }
        }
        let _ = writeln!(out, "}} {}_{};\n", cname, ename);
    }

    // User-defined structs
    for sdef in &chart.structs {
        let st_name = meta.struct_type(&sdef.name);
        let _ = writeln!(out, "typedef struct {{");
        if sdef.fields.is_empty() {
            let _ = writeln!(out, "    int _dummy;");
        } else {
            for (fname, fdt) in &sdef.fields {
                let _ = writeln!(out, "    {} {};", c_type(*fdt), sanitize_ident(fname));
            }
        }
        let _ = writeln!(out, "}} {}_{};\n", cname, st_name);
    }

    // Pending directed event entry
    let _ = writeln!(out, "typedef struct {{");
    let _ = writeln!(out, "    {}_Event event;", cname);
    let _ = writeln!(out, "    {}_StateId target;", cname);
    let _ = writeln!(out, "}} {}_PendingEvent;\n", cname);

    // Struct
    let _ = writeln!(out, "typedef struct {{");
    for sym in &chart.symbols {
        let sname = meta.sym_field(&sym.name);
        if let Some(len) = sym.array_len {
            let cap = len.max(1);
            let _ = writeln!(out, "    {} {}[{}];", c_type(sym.data_type), sname, cap);
        } else if let Some(ref st_name) = sym.struct_type {
            let st_c = format!("{}_{}", cname, meta.struct_type(st_name));
            let _ = writeln!(out, "    {} {};", st_c, sname);
            let _ = writeln!(out, "    {} prev_{};", st_c, sname);
        } else {
            let _ = writeln!(out, "    {} {};", c_type(sym.data_type), sname);
            let _ = writeln!(out, "    {} prev_{};", c_type(sym.data_type), sname);
        }
    }
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let _ = writeln!(out, "    {} msg_{}_buf[{}];", c_type(msg.data_type), mname, cap);
        let _ = writeln!(out, "    uint16_t msg_{}_head;", mname);
        let _ = writeln!(out, "    uint16_t msg_{}_len;", mname);
    }
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(out, "    {}_StateId active_{};", cname, rname);
                let _ = writeln!(out, "    uint64_t ticks_{};", rname);
            }
        }
    } else {
        let _ = writeln!(out, "    {}_StateId active_state;", cname);
        let _ = writeln!(out, "    uint64_t state_ticks;");
    }
    let _ = writeln!(out, "    bool active[{}];", arr_len);
    let _ = writeln!(out, "    bool entered[{}];", arr_len);
    let _ = writeln!(out, "    bool exited[{}];", arr_len);
    let _ = writeln!(out, "    uint64_t ticks[{}];", arr_len);
    let _ = writeln!(out, "    double elapsed[{}];", arr_len);
    let _ = writeln!(out, "    uint64_t event_counts[{}][{}];", arr_len, ev_arr_len);
    let _ = writeln!(out, "    int32_t history[{}];", arr_len);
    for &dh_id in &meta.deep_history_parents {
        let _ = writeln!(out, "    bool deep_history_{}[{}];", dh_id, arr_len);
    }
    let _ = writeln!(out, "    double dt;");
    let _ = writeln!(out, "    {}_PendingEvent pending_events[16];", cname);
    let _ = writeln!(out, "    uint8_t pending_head;");
    let _ = writeln!(out, "    uint8_t pending_len;");
    let _ = writeln!(out, "}} {};\n", cname);

    // Bounds-clamping helper for fixed-size arrays
    if chart.symbols.iter().any(|s| s.array_len.is_some()) {
        let _ = writeln!(
            out,
            "static inline int64_t {}_clamp_idx(int64_t idx, int64_t len) {{ return idx < 0 ? 0 : (idx >= len ? len - 1 : idx); }}\n",
            cname
        );
    }

    // Message ring-buffer helpers
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let ct = c_type(msg.data_type);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let def_val = fmt_val(msg.data_type.default_value(), msg.data_type);
        let _ = writeln!(
            out,
            "static inline void {}_send_msg_{}({} *self, {} val) {{",
            cname, mname, cname, ct
        );
        let _ = writeln!(
            out,
            "    if (self->msg_{}_len >= {}) {{ self->msg_{}_head = (uint16_t)((self->msg_{}_head + 1) % {}); self->msg_{}_len -= 1; }}",
            mname, cap, mname, mname, cap, mname
        );
        let _ = writeln!(
            out,
            "    uint16_t _slot = (uint16_t)((self->msg_{}_head + self->msg_{}_len) % {});",
            mname, mname, cap
        );
        let _ = writeln!(out, "    self->msg_{}_buf[_slot] = val;", mname);
        let _ = writeln!(out, "    self->msg_{}_len += 1;", mname);
        let _ = writeln!(out, "}}");

        let _ = writeln!(
            out,
            "static inline {} {}_receive_{}({} *self) {{",
            ct, cname, mname, cname
        );
        let _ = writeln!(out, "    if (self->msg_{}_len == 0) return {};", mname, def_val);
        let _ = writeln!(out, "    {} _v = self->msg_{}_buf[self->msg_{}_head];", ct, mname, mname);
        let _ = writeln!(
            out,
            "    self->msg_{}_head = (uint16_t)((self->msg_{}_head + 1) % {});",
            mname, mname, cap
        );
        let _ = writeln!(out, "    self->msg_{}_len -= 1;", mname);
        let _ = writeln!(out, "    return _v;");
        let _ = writeln!(out, "}}");

        let _ = writeln!(
            out,
            "static inline {} {}_peek_{}(const {} *self) {{",
            ct, cname, mname, cname
        );
        let _ = writeln!(
            out,
            "    return self->msg_{}_len == 0 ? {} : self->msg_{}_buf[self->msg_{}_head];",
            mname, def_val, mname, mname
        );
        let _ = writeln!(out, "}}");

        let _ = writeln!(
            out,
            "static inline bool {}_discard_{}({} *self) {{",
            cname, mname, cname
        );
        let _ = writeln!(out, "    if (self->msg_{}_len == 0) return false;", mname);
        let _ = writeln!(
            out,
            "    self->msg_{}_head = (uint16_t)((self->msg_{}_head + 1) % {});",
            mname, mname, cap
        );
        let _ = writeln!(out, "    self->msg_{}_len -= 1;", mname);
        let _ = writeln!(out, "    return true;");
        let _ = writeln!(out, "}}");

        let _ = writeln!(
            out,
            "static inline int64_t {}_length_{}(const {} *self) {{ return (int64_t)self->msg_{}_len; }}",
            cname, mname, cname, mname
        );
        let _ = writeln!(
            out,
            "static inline bool {}_has_msg_{}(const {} *self) {{ return self->msg_{}_len > 0; }}\n",
            cname, mname, cname, mname
        );
    }

    // Forward declarations for chart functions, truth tables, and state helpers
    for f in &chart.functions {
        let mut params_c = vec![format!("{} *self", cname)];
        let (disambiguated_params, _) = build_fn_ctx(f);
        for (ident, ptype) in &disambiguated_params {
            params_c.push(format!("{} {}", c_type(*ptype), ident));
        }
        let _ = writeln!(
            out,
            "static {} {}_fn_{}({});",
            c_type(f.return_type),
            cname,
            sanitize_ident(&f.name),
            params_c.join(", ")
        );
    }
    for tt in &chart.truth_tables {
        let _ = writeln!(out, "static void {}({} *self);", sanitize_ident(&tt.name), cname);
    }
    for st in &chart.states {
        let _ = writeln!(out, "static void {}_enter_single_{}({} *self);", cname, st.id, cname);
        let _ = writeln!(out, "static void {}_exit_single_{}({} *self);", cname, st.id, cname);
        if !chart.children_of(Some(st.id)).is_empty() {
            let _ = writeln!(
                out,
                "static void {}_enter_container_{}({} *self, bool allow_history);",
                cname, st.id, cname
            );
            let _ = writeln!(
                out,
                "static void {}_exit_descendants_{}({} *self);",
                cname, st.id, cname
            );
        }
        let _ = writeln!(
            out,
            "static void {}_step_state_{}({} *self, {}_Event event);",
            cname, st.id, cname, cname
        );
    }
    if !chart.states.is_empty() {
        let _ = writeln!(out, "static void {}_exit_descendants_root({} *self);", cname, cname);
        let _ = writeln!(
            out,
            "static void {}_enter_container_root({} *self, bool allow_history);",
            cname, cname
        );
    }
    let _ = writeln!(out, "");

    // Chart functions
    for f in &chart.functions {
        let mut params_c = vec![format!("{} *self", cname)];
        let (disambiguated_params, fn_ctx) = build_fn_ctx(f);
        for (ident, ptype) in &disambiguated_params {
            params_c.push(format!("{} {}", c_type(*ptype), ident));
        }
        let rt = c_type(f.return_type);
        let def_ret = fmt_val(f.return_type.default_value(), f.return_type);
        let _ = writeln!(
            out,
            "static {} {}_fn_{}({}) {{",
            rt,
            cname,
            sanitize_ident(&f.name),
            params_c.join(", ")
        );
        let _ = writeln!(out, "    (void)self;");
        let _ = writeln!(out, "    {} result = {};", rt, def_ret);
        if let Ok(stmts) = parse_stmts(&f.body) {
            out.push_str(&fmt_stmts_c_impl(
                &stmts,
                chart,
                &meta,
                None,
                false,
                "    ",
                Some(&fn_ctx),
                true,
            ));
        }
        let _ = writeln!(out, "    return result;");
        let _ = writeln!(out, "}}\n");
    }

    // Truth table helpers
    for tt in &chart.truth_tables {
        let tt_name = sanitize_ident(&tt.name);
        let _ = writeln!(out, "static void {}({} *self) {{", tt_name, cname);
        for (i, dec) in tt.decisions.iter().enumerate() {
            let cond_parts: Vec<String> = tt
                .conditions
                .iter()
                .enumerate()
                .filter_map(|(r, c)| {
                    let cell = dec.cells.get(r).copied().unwrap_or(TtCell::DontCare);
                    let expr_s = match crate::lang::parse_expr(&c.expression) {
                        Ok(e) => fmt_expr_c(&e, chart, &meta, None, false),
                        Err(_) => "false".to_string(),
                    };
                    match cell {
                        TtCell::True => Some(format!("({})", expr_s)),
                        TtCell::False => Some(format!("!({})", expr_s)),
                        TtCell::DontCare => None,
                    }
                })
                .collect();
            let kw = if i == 0 { "if" } else { "else if" };
            let cond_str = if cond_parts.is_empty() {
                "true".to_string()
            } else {
                cond_parts.join(" && ")
            };
            let _ = writeln!(out, "    {} ({}) {{", kw, cond_str);
            if let Some(act) = tt.actions.get(dec.action_index) {
                if let Ok(stmts) = parse_stmts(&act.statements) {
                    out.push_str(&fmt_stmts_c(&stmts, chart, &meta, None, false, "        "));
                }
            }
            let _ = writeln!(out, "    }}");
        }
        let _ = writeln!(out, "}}\n");
    }

    // Enter single / Exit single / Enter container / Exit descendants
    for st in &chart.states {
        let idx = meta.idx(st.id);
        let _ = writeln!(out, "static void {}_enter_single_{}({} *self) {{", cname, st.id, cname);
        let _ = writeln!(out, "    if (self->active[{}]) return;", idx);
        let _ = writeln!(out, "    self->active[{}] = true;", idx);
        let _ = writeln!(out, "    self->entered[{}] = true;", idx);
        let _ = writeln!(out, "    self->ticks[{}] = 0;", idx);
        let _ = writeln!(out, "    self->elapsed[{}] = 0.0;", idx);
        let _ = writeln!(
            out,
            "    for (int e = 0; e < {}; ++e) {{ self->event_counts[{}][e] = 0; }}",
            ev_arr_len, idx
        );
        if meta.is_parallel && !meta.roots.is_empty() {
            if let Some(&rid) = meta.root_of.get(&st.id) {
                if let Some(r) = chart.state(rid) {
                    let rname = sanitize_ident(&r.name).to_lowercase();
                    let _ = writeln!(out, "    self->active_{} = {};", rname, meta.c_enum(st.id));
                    let _ = writeln!(out, "    self->ticks_{} = 0;", rname);
                }
            }
        } else {
            let _ = writeln!(out, "    self->active_state = {};", meta.c_enum(st.id));
            let _ = writeln!(out, "    self->state_ticks = 0;");
        }
        if let Some(parsed) = meta.state_actions.get(&st.id) {
            if !parsed.entry.is_empty() {
                out.push_str(&fmt_stmts_c(&parsed.entry, chart, &meta, Some(idx), false, "    "));
            }
        }
        let _ = writeln!(out, "}}\n");

        let _ = writeln!(out, "static void {}_exit_single_{}({} *self) {{", cname, st.id, cname);
        let _ = writeln!(out, "    if (!self->active[{}]) return;", idx);
        let _ = writeln!(out, "    self->active[{}] = false;", idx);
        let _ = writeln!(out, "    self->exited[{}] = true;", idx);
        if let Some(parsed) = meta.state_actions.get(&st.id) {
            if !parsed.exit.is_empty() {
                out.push_str(&fmt_stmts_c(&parsed.exit, chart, &meta, Some(idx), false, "    "));
            }
        }
        let _ = writeln!(out, "    self->ticks[{}] = 0;", idx);
        let _ = writeln!(out, "    self->elapsed[{}] = 0.0;", idx);
        let _ = writeln!(
            out,
            "    for (int e = 0; e < {}; ++e) {{ self->event_counts[{}][e] = 0; }}",
            ev_arr_len, idx
        );
        let _ = writeln!(out, "}}\n");

        let children = chart.children_of(Some(st.id));
        if !children.is_empty() {
            emit_c_exit_descendants(&mut out, chart, &meta, Some(st.id));
            emit_c_enter_container(&mut out, chart, &meta, Some(st.id));
        }
    }

    if !chart.states.is_empty() {
        emit_c_exit_descendants(&mut out, chart, &meta, None);
        emit_c_enter_container(&mut out, chart, &meta, None);
    }

    // Step state functions
    for st in &chart.states {
        emit_c_step_state(&mut out, chart, &meta, st);
    }

    let _ = writeln!(out, "static void {}_drain_pending_events({} *self);\n", cname, cname);

    // Init
    let _ = writeln!(out, "void {}_init({} *self) {{", cname, cname);
    for sym in &chart.symbols {
        let sname = meta.sym_field(&sym.name);
        if let Some(len) = sym.array_len {
            let cap = len.max(1);
            let v = fmt_val(sym.initial_value, sym.data_type);
            let _ = writeln!(
                out,
                "    for (int _i = 0; _i < {}; ++_i) {{ self->{}[_i] = {}; }}",
                cap, sname, v
            );
        } else if let Some(ref st_name) = sym.struct_type {
            if let Some(sdef) = chart.struct_by_name(st_name) {
                for (fname, fdt) in &sdef.fields {
                    let fv = fmt_val(fdt.default_value(), *fdt);
                    let _ = writeln!(out, "    self->{}.{} = {};", sname, sanitize_ident(fname), fv);
                }
            }
            let _ = writeln!(out, "    self->prev_{} = self->{};", sname, sname);
        } else {
            let v = fmt_val(sym.initial_value, sym.data_type);
            let _ = writeln!(out, "    self->{} = {};", sname, v);
            let _ = writeln!(out, "    self->prev_{} = {};", sname, v);
        }
    }
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let def_val = fmt_val(msg.data_type.default_value(), msg.data_type);
        let _ = writeln!(
            out,
            "    for (int _i = 0; _i < {}; ++_i) {{ self->msg_{}_buf[_i] = {}; }}",
            cap, mname, def_val
        );
        let _ = writeln!(out, "    self->msg_{}_head = 0;", mname);
        let _ = writeln!(out, "    self->msg_{}_len = 0;", mname);
    }
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(out, "    self->active_{} = {}_STATE_NONE;", rname, cname);
                let _ = writeln!(out, "    self->ticks_{} = 0;", rname);
            }
        }
    } else {
        let _ = writeln!(out, "    self->active_state = {}_STATE_NONE;", cname);
        let _ = writeln!(out, "    self->state_ticks = 0;");
    }
    let _ = writeln!(out, "    for (int i = 0; i < {}; ++i) {{", arr_len);
    let _ = writeln!(out, "        self->active[i] = false;");
    let _ = writeln!(out, "        self->entered[i] = false;");
    let _ = writeln!(out, "        self->exited[i] = false;");
    let _ = writeln!(out, "        self->ticks[i] = 0;");
    let _ = writeln!(out, "        self->elapsed[i] = 0.0;");
    let _ = writeln!(
        out,
        "        for (int e = 0; e < {}; ++e) {{ self->event_counts[i][e] = 0; }}",
        ev_arr_len
    );
    let _ = writeln!(out, "        self->history[i] = -1;");
    for &dh_id in &meta.deep_history_parents {
        let _ = writeln!(out, "        self->deep_history_{}[i] = false;", dh_id);
    }
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "    self->dt = 0.5;");
    let _ = writeln!(out, "    self->pending_head = 0;");
    let _ = writeln!(out, "    self->pending_len = 0;");
    if !chart.states.is_empty() {
        let _ = writeln!(out, "    {}_enter_container_root(self, false);", cname);
    }
    let _ = writeln!(out, "    {}_drain_pending_events(self);", cname);
    for sym in &chart.symbols {
        if sym.array_len.is_some() {
            continue;
        }
        let sname = meta.sym_field(&sym.name);
        let _ = writeln!(out, "    self->prev_{} = self->{};", sname, sname);
    }
    let _ = writeln!(out, "}}\n");

    // Step pass
    let _ = writeln!(
        out,
        "static void {}_step_pass({} *self, {}_Event event) {{",
        cname, cname, cname
    );
    if !chart.states.is_empty() {
        if meta.is_parallel {
            for &rid in &meta.roots {
                let r_idx = meta.idx(rid);
                let _ = writeln!(
                    out,
                    "    if (self->active[{}]) {{ {}_step_state_{}(self, event); }}",
                    r_idx, cname, rid
                );
            }
        } else {
            for (i, &rid) in meta.roots.iter().enumerate() {
                let r_idx = meta.idx(rid);
                let kw = if i == 0 { "if" } else { "else if" };
                let _ = writeln!(
                    out,
                    "    {} (self->active[{}]) {{ {}_step_state_{}(self, event); }}",
                    kw, r_idx, cname, rid
                );
            }
        }
    }
    let _ = writeln!(out, "}}\n");

    // Step targeted
    let _ = writeln!(
        out,
        "static void {}_step_targeted({} *self, {}_Event event, {}_StateId target) {{",
        cname, cname, cname, cname
    );
    if chart.states.is_empty() {
        let _ = writeln!(out, "    (void)self; (void)event; (void)target;");
    } else {
        let _ = writeln!(out, "    switch (target) {{");
        for st in &chart.states {
            let s_idx = meta.idx(st.id);
            let _ = writeln!(out, "        case {}:", meta.c_enum(st.id));
            let _ = writeln!(
                out,
                "            if (self->active[{}]) {{ {}_step_state_{}(self, event); }}",
                s_idx, cname, st.id
            );
            let _ = writeln!(out, "            break;");
        }
        let _ = writeln!(out, "        default: break;");
        let _ = writeln!(out, "    }}");
    }
    let _ = writeln!(out, "}}\n");

    // Drain pending events
    let _ = writeln!(
        out,
        "static void {}_drain_pending_events({} *self) {{",
        cname, cname
    );
    let _ = writeln!(out, "    uint8_t broadcasts = 0;");
    let _ = writeln!(out, "    while (self->pending_len > 0 && broadcasts < 8) {{");
    let _ = writeln!(
        out,
        "        {}_PendingEvent pev = self->pending_events[self->pending_head];",
        cname
    );
    let _ = writeln!(out, "        self->pending_head = (self->pending_head + 1) % 16;");
    let _ = writeln!(out, "        self->pending_len -= 1;");
    let _ = writeln!(out, "        broadcasts += 1;");
    let _ = writeln!(out, "        if (pev.target == {}_STATE_NONE) {{", cname);
    let _ = writeln!(out, "            {}_step_pass(self, pev.event);", cname);
    let _ = writeln!(out, "        }} else {{");
    let _ = writeln!(out, "            {}_step_targeted(self, pev.event, pev.target);", cname);
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "    self->pending_head = 0;");
    let _ = writeln!(out, "    self->pending_len = 0;");
    let _ = writeln!(out, "}}\n");

    // Step
    let _ = writeln!(
        out,
        "void {}_step({} *self, {}_Event event) {{",
        cname, cname, cname
    );
    if n_states > 0 {
        let _ = writeln!(out, "    for (int i = 0; i < {}; ++i) {{", n_states);
        let _ = writeln!(out, "        self->entered[i] = false;");
        let _ = writeln!(out, "        self->exited[i] = false;");
        let _ = writeln!(out, "        if (self->active[i]) {{");
        let _ = writeln!(out, "            self->ticks[i] += 1;");
        let _ = writeln!(out, "            self->elapsed[i] += self->dt;");
        let _ = writeln!(out, "        }}");
        let _ = writeln!(out, "    }}");
    }
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(out, "    self->ticks_{} += 1;", rname);
            }
        }
    } else {
        let _ = writeln!(out, "    self->state_ticks += 1;");
    }
    let _ = writeln!(out, "    {}_step_pass(self, event);", cname);
    let _ = writeln!(out, "    {}_drain_pending_events(self);", cname);
    for sym in &chart.symbols {
        if sym.array_len.is_some() {
            continue;
        }
        let sname = meta.sym_field(&sym.name);
        let _ = writeln!(out, "    self->prev_{} = self->{};", sname, sname);
    }
    let _ = writeln!(out, "}}");

    out
}

fn emit_c_exit_descendants(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    parent: Option<StateId>,
) {
    let cname = &meta.cname;
    let fn_suffix = parent.map(|id| id.to_string()).unwrap_or_else(|| "root".into());
    let _ = writeln!(
        out,
        "static void {}_exit_descendants_{}({} *self) {{",
        cname, fn_suffix, cname
    );
    let mut children = chart.children_of(parent);
    children.reverse();
    for cid in children {
        let c_idx = meta.idx(cid);
        let _ = writeln!(out, "    if (self->active[{}]) {{", c_idx);
        if let Some(pid) = parent {
            let p_idx = meta.idx(pid);
            if chart
                .state(pid)
                .is_some_and(|s| s.decomposition == Decomposition::Exclusive)
            {
                let _ = writeln!(out, "        self->history[{}] = {};", p_idx, c_idx);
            }
            if chart.history_junction_in(pid) == Some(JunctionKind::DeepHistory) {
                for st in &chart.states {
                    let s_idx = meta.idx(st.id);
                    if st.id != pid && chart.is_ancestor(pid, st.id) {
                        let _ = writeln!(
                            out,
                            "        self->deep_history_{}[{}] = self->active[{}];",
                            pid, s_idx, s_idx
                        );
                    } else {
                        let _ = writeln!(
                            out,
                            "        self->deep_history_{}[{}] = false;",
                            pid, s_idx
                        );
                    }
                }
            }
        }
        if !chart.children_of(Some(cid)).is_empty() {
            let _ = writeln!(out, "        {}_exit_descendants_{}(self);", cname, cid);
        }
        let _ = writeln!(out, "        {}_exit_single_{}(self);", cname, cid);
        let _ = writeln!(out, "    }}");
    }
    let _ = writeln!(out, "}}\n");
}

fn emit_c_enter_container(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    parent: Option<StateId>,
) {
    let cname = &meta.cname;
    let fn_suffix = parent.map(|id| id.to_string()).unwrap_or_else(|| "root".into());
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

    let _ = writeln!(
        out,
        "static void {}_enter_container_{}({} *self, bool allow_history) {{",
        cname, fn_suffix, cname
    );
    if decomp == Decomposition::Parallel {
        let _ = writeln!(out, "    (void)allow_history;");
        for cid in &children {
            let _ = writeln!(out, "    {}_enter_single_{}(self);", cname, cid);
            if !chart.children_of(Some(*cid)).is_empty() {
                let _ = writeln!(
                    out,
                    "    {}_enter_container_{}(self, allow_history);",
                    cname, cid
                );
            }
        }
        let _ = writeln!(out, "}}\n");
        return;
    }

    // Exclusive container: check history if re-entering
    if let Some(pid) = parent {
        let p_idx = meta.idx(pid);
        match chart.history_junction_in(pid) {
            Some(JunctionKind::DeepHistory) => {
                let _ = writeln!(out, "    if (allow_history) {{");
                let _ = writeln!(out, "        bool any_dh = false;");
                let _ = writeln!(
                    out,
                    "        for (int i = 0; i < {}; ++i) {{ if (self->deep_history_{}[i]) {{ any_dh = true; break; }} }}",
                    chart.states.len().max(1),
                    pid
                );
                let _ = writeln!(out, "        if (any_dh) {{");
                for st in chart.states_sorted_by_depth() {
                    if st.id != pid && chart.is_ancestor(pid, st.id) {
                        let s_idx = meta.idx(st.id);
                        let _ = writeln!(
                            out,
                            "            if (self->deep_history_{}[{}]) {{ {}_enter_single_{}(self); }}",
                            pid, s_idx, cname, st.id
                        );
                    }
                }
                let _ = writeln!(out, "            return;");
                let _ = writeln!(out, "        }}");
                let _ = writeln!(out, "    }}");
            }
            Some(JunctionKind::History) => {
                let _ = writeln!(out, "    if (allow_history && self->history[{}] >= 0) {{", p_idx);
                let _ = writeln!(out, "        switch (self->history[{}]) {{", p_idx);
                for cid in &children {
                    let c_idx = meta.idx(*cid);
                    let _ = writeln!(out, "            case {}: {{", c_idx);
                    let _ = writeln!(out, "                {}_enter_single_{}(self);", cname, cid);
                    if !chart.children_of(Some(*cid)).is_empty() {
                        let _ = writeln!(
                            out,
                            "                {}_enter_container_{}(self, true);",
                            cname, cid
                        );
                    }
                    let _ = writeln!(out, "                return;");
                    let _ = writeln!(out, "            }}");
                }
                let _ = writeln!(out, "            default: break;");
                let _ = writeln!(out, "        }}");
                let _ = writeln!(out, "    }}");
            }
            _ => {
                let _ = writeln!(out, "    (void)allow_history;");
            }
        }
    } else {
        let _ = writeln!(out, "    (void)allow_history;");
    }

    // Default transitions
    let ctx_idx = parent.map(|p| meta.idx(p)).or_else(|| Some(meta.idx(children[0])));
    let defaults: Vec<TransitionId> = chart
        .default_transitions_for(parent)
        .into_iter()
        .map(|t| t.id)
        .collect();
    for tid in defaults {
        let mut visited = HashSet::new();
        let mut cond_acts = Vec::new();
        let mut trans_acts = Vec::new();
        emit_c_default_transition(
            out,
            chart,
            meta,
            tid,
            ctx_idx,
            "    ",
            &mut visited,
            &mut cond_acts,
            &mut trans_acts,
        );
    }

    // Fallback: enter first child
    let first = children[0];
    let _ = writeln!(out, "    {}_enter_single_{}(self);", cname, first);
    if !chart.children_of(Some(first)).is_empty() {
        let _ = writeln!(out, "    {}_enter_container_{}(self, false);", cname, first);
    }
    let _ = writeln!(out, "}}\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_c_default_transition(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    tid: TransitionId,
    ctx_idx: Option<usize>,
    indent: &str,
    visited: &mut HashSet<JunctionId>,
    cond_acts: &mut Vec<Vec<Stmt>>,
    trans_acts: &mut Vec<Vec<Stmt>>,
) {
    let Some(tr) = chart.transition(tid) else {
        return;
    };
    let Ok(parsed) = parse_transition_label(&tr.label) else {
        return;
    };
    let cond_str = parsed
        .condition
        .as_ref()
        .map(|c| fmt_expr_c(c, chart, meta, ctx_idx, false))
        .unwrap_or_else(|| "true".to_string());

    let _ = writeln!(out, "{}if ({}) {{", indent, cond_str);
    let inner_indent = format!("{}    ", indent);
    cond_acts.push(parsed.condition_action.clone());
    trans_acts.push(parsed.transition_action.clone());

    match tr.target {
        Endpoint::State(target_id) => {
            for ca in cond_acts.iter() {
                if !ca.is_empty() {
                    out.push_str(&fmt_stmts_c(ca, chart, meta, ctx_idx, false, &inner_indent));
                }
            }
            for ta in trans_acts.iter() {
                if !ta.is_empty() {
                    out.push_str(&fmt_stmts_c(ta, chart, meta, ctx_idx, false, &inner_indent));
                }
            }
            let _ = writeln!(
                out,
                "{}{}_enter_single_{}(self);",
                inner_indent, meta.cname, target_id
            );
            if !chart.children_of(Some(target_id)).is_empty() {
                let _ = writeln!(
                    out,
                    "{}{}_enter_container_{}(self, false);",
                    inner_indent, meta.cname, target_id
                );
            }
            let _ = writeln!(out, "{}return;", inner_indent);
        }
        Endpoint::Junction(jid) => {
            if let Some(j) = chart.junction(jid) {
                if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory) {
                    if let Some(target_id) = j.parent {
                        for ca in cond_acts.iter() {
                            if !ca.is_empty() {
                                out.push_str(&fmt_stmts_c(
                                    ca,
                                    chart,
                                    meta,
                                    ctx_idx,
                                    false,
                                    &inner_indent,
                                ));
                            }
                        }
                        for ta in trans_acts.iter() {
                            if !ta.is_empty() {
                                out.push_str(&fmt_stmts_c(
                                    ta,
                                    chart,
                                    meta,
                                    ctx_idx,
                                    false,
                                    &inner_indent,
                                ));
                            }
                        }
                        let _ = writeln!(
                            out,
                            "{}{}_enter_single_{}(self);",
                            inner_indent, meta.cname, target_id
                        );
                        if !chart.children_of(Some(target_id)).is_empty() {
                            let _ = writeln!(
                                out,
                                "{}{}_enter_container_{}(self, true);",
                                inner_indent, meta.cname, target_id
                            );
                        }
                        let _ = writeln!(out, "{}return;", inner_indent);
                    }
                    cond_acts.pop();
                    trans_acts.pop();
                    let _ = writeln!(out, "{}}}", indent);
                    return;
                }
            }
            if visited.insert(jid) {
                let outgoing: Vec<TransitionId> = chart
                    .outgoing_transitions(Endpoint::Junction(jid))
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                for next_tid in outgoing {
                    emit_c_default_transition(
                        out,
                        chart,
                        meta,
                        next_tid,
                        ctx_idx,
                        &inner_indent,
                        visited,
                        cond_acts,
                        trans_acts,
                    );
                }
                visited.remove(&jid);
            }
        }
    }

    cond_acts.pop();
    trans_acts.pop();
    let _ = writeln!(out, "{}}}", indent);
}

fn emit_c_step_state(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    st: &crate::model::StateNode,
) {
    let cname = &meta.cname;
    let idx = meta.idx(st.id);
    let _ = writeln!(
        out,
        "static void {}_step_state_{}({} *self, {}_Event event) {{",
        cname, st.id, cname, cname
    );
    let _ = writeln!(out, "    if (!self->active[{}]) return;", idx);
    if !chart.events.is_empty() {
        let _ = writeln!(
            out,
            "    if (event != {}_EVENT_NONE) {{ self->event_counts[{}][(int)event - 1] += 1; }}",
            cname, idx
        );
    }

    let all_outgoing = chart.outgoing_transitions(Endpoint::State(st.id));
    let outer_outgoing: Vec<TransitionId> = all_outgoing
        .iter()
        .filter(|t| !t.is_inner)
        .map(|t| t.id)
        .collect();
    let inner_outgoing: Vec<TransitionId> = all_outgoing
        .iter()
        .filter(|t| t.is_inner)
        .map(|t| t.id)
        .collect();

    let mut emitted_any = false;
    let mut prev_was_junction = false;
    for tid in outer_outgoing {
        let mut visited = HashSet::new();
        let mut trans_acts = Vec::new();
        let emitted = emit_c_transition_branch(
            out,
            chart,
            meta,
            st.id,
            idx,
            tid,
            false,
            "    ",
            emitted_any && !prev_was_junction,
            &mut visited,
            &mut trans_acts,
        );
        if emitted {
            emitted_any = true;
            prev_was_junction = chart
                .transition(tid)
                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
        }
    }

    // No outer transition fired: during, on <event>, and on_temporal
    if let Some(parsed) = meta.state_actions.get(&st.id) {
        if !parsed.during.is_empty() {
            out.push_str(&fmt_stmts_c(&parsed.during, chart, meta, Some(idx), true, "    "));
        }
        for (ev_name, stmts) in &parsed.on_event {
            if !stmts.is_empty() && chart.events.iter().any(|e| e.name == *ev_name) {
                let _ = writeln!(
                    out,
                    "    if (event == {}_EVENT_{}) {{",
                    cname,
                    sanitize_ident(ev_name).to_uppercase()
                );
                out.push_str(&fmt_stmts_c(stmts, chart, meta, Some(idx), true, "        "));
                let _ = writeln!(out, "    }}");
            }
        }
        for (pred, stmts) in &parsed.on_temporal {
            if !stmts.is_empty() {
                let pred_s = fmt_expr_c(pred, chart, meta, Some(idx), true);
                let _ = writeln!(out, "    if ({}) {{", pred_s);
                out.push_str(&fmt_stmts_c(stmts, chart, meta, Some(idx), true, "        "));
                let _ = writeln!(out, "    }}");
            }
        }
    }
    let _ = writeln!(out, "    (void)event;");

    // Inner transitions (preserve st.id, exit/re-enter descendants only)
    let mut inner_emitted_any = false;
    let mut inner_prev_was_junction = false;
    for tid in inner_outgoing {
        let mut visited = HashSet::new();
        let mut trans_acts = Vec::new();
        let emitted = emit_c_transition_branch(
            out,
            chart,
            meta,
            st.id,
            idx,
            tid,
            true,
            "    ",
            inner_emitted_any && !inner_prev_was_junction,
            &mut visited,
            &mut trans_acts,
        );
        if emitted {
            inner_emitted_any = true;
            inner_prev_was_junction = chart
                .transition(tid)
                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
        }
    }

    // Step active child(ren)
    let children = chart.children_of(Some(st.id));
    if !children.is_empty() {
        if st.decomposition == Decomposition::Parallel {
            for cid in children {
                let c_idx = meta.idx(cid);
                let _ = writeln!(
                    out,
                    "    if (self->active[{}]) {{ {}_step_state_{}(self, event); }}",
                    c_idx, cname, cid
                );
            }
        } else {
            for (i, cid) in children.iter().enumerate() {
                let c_idx = meta.idx(*cid);
                let kw = if i == 0 { "if" } else { "else if" };
                let _ = writeln!(
                    out,
                    "    {} (self->active[{}]) {{ {}_step_state_{}(self, event); }}",
                    kw, c_idx, cname, cid
                );
            }
        }
    }

    let _ = writeln!(out, "}}\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_c_transition_branch(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    src_state: StateId,
    ctx_idx: usize,
    tid: TransitionId,
    is_inner: bool,
    indent: &str,
    use_else_if: bool,
    visited: &mut HashSet<JunctionId>,
    trans_acts: &mut Vec<Vec<Stmt>>,
) -> bool {
    let Some(tr) = chart.transition(tid) else {
        return false;
    };
    let Ok(parsed) = parse_transition_label(&tr.label) else {
        return false;
    };
    let mut checks = Vec::new();
    if let Some(ref ev) = parsed.event {
        if chart.events.iter().any(|e| e.name == *ev) {
            checks.push(format!(
                "event == {}_EVENT_{}",
                meta.cname,
                sanitize_ident(ev).to_uppercase()
            ));
        } else {
            checks.push("false".to_string());
        }
    }
    if let Some(ref cond) = parsed.condition {
        checks.push(fmt_expr_c(cond, chart, meta, Some(ctx_idx), true));
    }
    let cond_str = if checks.is_empty() {
        "true".to_string()
    } else {
        checks.join(" && ")
    };

    let kw = if use_else_if { "else if" } else { "if" };
    let _ = writeln!(out, "{}{} ({}) {{", indent, kw, cond_str);
    let inner_indent = format!("{}    ", indent);

    if !parsed.condition_action.is_empty() {
        out.push_str(&fmt_stmts_c(
            &parsed.condition_action,
            chart,
            meta,
            Some(ctx_idx),
            true,
            &inner_indent,
        ));
    }
    trans_acts.push(parsed.transition_action.clone());

    match tr.target {
        Endpoint::State(dst_id) => {
            emit_c_fire_to_state(
                out,
                chart,
                meta,
                src_state,
                dst_id,
                ctx_idx,
                is_inner && chart.is_ancestor(src_state, dst_id),
                trans_acts,
                &inner_indent,
            );
            let _ = writeln!(out, "{}return;", inner_indent);
        }
        Endpoint::Junction(jid) => {
            if let Some(j) = chart.junction(jid) {
                if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory) {
                    if let Some(dst_id) = j.parent {
                        emit_c_fire_to_state(
                            out,
                            chart,
                            meta,
                            src_state,
                            dst_id,
                            ctx_idx,
                            is_inner && chart.is_ancestor(src_state, dst_id),
                            trans_acts,
                            &inner_indent,
                        );
                        let _ = writeln!(out, "{}return;", inner_indent);
                    }
                    trans_acts.pop();
                    let _ = writeln!(out, "{}}}", indent);
                    return true;
                }
            }
            if visited.insert(jid) {
                let outgoing: Vec<TransitionId> = chart
                    .outgoing_transitions(Endpoint::Junction(jid))
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                if outgoing.is_empty() {
                    // Terminating connective junction: condition actions already ran; transition actions are skipped.
                    let _ = writeln!(out, "{}return;", inner_indent);
                } else {
                    let mut sub_emitted = false;
                    let mut prev_j = false;
                    for next_tid in outgoing {
                        let ok = emit_c_transition_branch(
                            out,
                            chart,
                            meta,
                            src_state,
                            ctx_idx,
                            next_tid,
                            is_inner,
                            &inner_indent,
                            sub_emitted && !prev_j,
                            visited,
                            trans_acts,
                        );
                        if ok {
                            sub_emitted = true;
                            prev_j = chart
                                .transition(next_tid)
                                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
                        }
                    }
                }
                visited.remove(&jid);
            }
        }
    }

    trans_acts.pop();
    let _ = writeln!(out, "{}}}", indent);
    true
}

#[allow(clippy::too_many_arguments)]
fn emit_c_fire_to_state(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    src_state: StateId,
    dst_state: StateId,
    ctx_idx: usize,
    is_inner: bool,
    trans_acts: &[Vec<Stmt>],
    indent: &str,
) {
    let cname = &meta.cname;
    let effective_inner = is_inner && chart.is_ancestor(src_state, dst_state);
    if effective_inner {
        if !chart.children_of(Some(src_state)).is_empty() {
            let _ = writeln!(out, "{}{}_exit_descendants_{}(self);", indent, cname, src_state);
        }
        for ta in trans_acts {
            if !ta.is_empty() {
                out.push_str(&fmt_stmts_c(ta, chart, meta, Some(ctx_idx), true, indent));
            }
        }
        let dst_ancestors = chart.ancestors_of(dst_state);
        let start_idx = dst_ancestors
            .iter()
            .position(|&id| id == src_state)
            .map(|i| i + 1)
            .unwrap_or(0);
        for i in start_idx..dst_ancestors.len() {
            let sid = dst_ancestors[i];
            let _ = writeln!(out, "{}{}_enter_single_{}(self);", indent, cname, sid);
            if chart
                .state(sid)
                .is_some_and(|s| s.decomposition == Decomposition::Parallel)
            {
                let next_in_path = dst_ancestors.get(i + 1).copied();
                for child_id in chart.children_of(Some(sid)) {
                    if next_in_path != Some(child_id) {
                        let _ = writeln!(out, "{}{}_enter_single_{}(self);", indent, cname, child_id);
                        if !chart.children_of(Some(child_id)).is_empty() {
                            let _ = writeln!(
                                out,
                                "{}{}_enter_container_{}(self, true);",
                                indent, cname, child_id
                            );
                        }
                    }
                }
            }
        }
        if !chart.children_of(Some(dst_state)).is_empty() {
            let _ = writeln!(
                out,
                "{}{}_enter_container_{}(self, true);",
                indent, cname, dst_state
            );
        }
        return;
    }

    let lca = chart.lca(src_state, dst_state);
    match lca {
        Some(lca_id) => {
            if !chart.children_of(Some(lca_id)).is_empty() {
                let _ = writeln!(out, "{}{}_exit_descendants_{}(self);", indent, cname, lca_id);
            }
        }
        None => {
            let _ = writeln!(out, "{}{}_exit_descendants_root(self);", indent, cname);
        }
    }

    for ta in trans_acts {
        if !ta.is_empty() {
            out.push_str(&fmt_stmts_c(ta, chart, meta, Some(ctx_idx), true, indent));
        }
    }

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
        let _ = writeln!(out, "{}{}_enter_single_{}(self);", indent, cname, sid);
        if chart
            .state(sid)
            .is_some_and(|s| s.decomposition == Decomposition::Parallel)
        {
            let next_in_path = dst_ancestors.get(i + 1).copied();
            for child_id in chart.children_of(Some(sid)) {
                if next_in_path != Some(child_id) {
                    let _ = writeln!(out, "{}{}_enter_single_{}(self);", indent, cname, child_id);
                    if !chart.children_of(Some(child_id)).is_empty() {
                        let _ = writeln!(
                            out,
                            "{}{}_enter_container_{}(self, true);",
                            indent, cname, child_id
                        );
                    }
                }
            }
        }
    }
    if !chart.children_of(Some(dst_state)).is_empty() {
        let _ = writeln!(
            out,
            "{}{}_enter_container_{}(self, true);",
            indent, cname, dst_state
        );
    }
}

pub fn generate_rust(chart: &Chart) -> String {
    let meta = CodegenMeta::new(chart);
    let cname = &meta.cname;
    let n_states = chart.states.len();
    let arr_len = n_states.max(1);
    let n_events = chart.events.len();
    let ev_arr_len = n_events.max(1);

    let mut out = String::new();
    let _ = writeln!(out, "// Auto-generated Rust StateForge module for {}", chart.name);
    let _ = writeln!(
        out,
        "#![allow(dead_code, non_camel_case_types, unused_variables, unused_parens, unused_mut)]\n"
    );

    // Events enum
    let _ = writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
    let _ = writeln!(out, "pub enum {}Event {{", cname);
    for ev in &chart.events {
        let _ = writeln!(out, "    {},", sanitize_ident(&ev.name));
    }
    let _ = writeln!(out, "}}\n");

    // States enum
    let _ = writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
    let _ = writeln!(out, "pub enum {}State {{", cname);
    for st in &chart.states {
        let _ = writeln!(out, "    {},", meta.r_variant(st.id));
    }
    if chart.states.is_empty() {
        let _ = writeln!(out, "    Empty,");
    }
    let _ = writeln!(out, "}}\n");

    // User-defined enums
    for edef in &chart.enums {
        let ename = meta.enum_type(&edef.name);
        let _ = writeln!(out, "#[repr(i64)]");
        let _ = writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
        let _ = writeln!(out, "pub enum {}{} {{", cname, ename);
        if edef.variants.is_empty() {
            let _ = writeln!(out, "    _None = 0,");
        } else {
            for (vname, val) in &edef.variants {
                let _ = writeln!(out, "    {} = {},", sanitize_ident(vname), val);
            }
        }
        let _ = writeln!(out, "}}\n");
    }

    // User-defined structs
    for sdef in &chart.structs {
        let st_name = meta.struct_type(&sdef.name);
        let _ = writeln!(out, "#[derive(Debug, Clone, Copy, Default, PartialEq)]");
        let _ = writeln!(out, "pub struct {}{} {{", cname, st_name);
        for (fname, fdt) in &sdef.fields {
            let _ = writeln!(out, "    pub {}: {},", sanitize_ident(fname), rust_type(*fdt));
        }
        let _ = writeln!(out, "}}\n");
    }

    // Struct
    let _ = writeln!(out, "#[derive(Debug, Clone)]");
    let _ = writeln!(out, "pub struct {} {{", cname);
    for sym in &chart.symbols {
        let sname = meta.sym_field(&sym.name);
        if let Some(len) = sym.array_len {
            let _ = writeln!(out, "    pub {}: [{}; {}],", sname, rust_type(sym.data_type), len);
        } else if let Some(ref st_name) = sym.struct_type {
            let st_r = format!("{}{}", cname, meta.struct_type(st_name));
            let _ = writeln!(out, "    pub {}: {},", sname, st_r);
            let _ = writeln!(out, "    prev_{}: {},", sname, st_r);
        } else {
            let _ = writeln!(out, "    pub {}: {},", sname, rust_type(sym.data_type));
            let _ = writeln!(out, "    prev_{}: {},", sname, rust_type(sym.data_type));
        }
    }
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let _ = writeln!(out, "    msg_{}_buf: [{}; {}],", mname, rust_type(msg.data_type), cap);
        let _ = writeln!(out, "    msg_{}_head: usize,", mname);
        let _ = writeln!(out, "    msg_{}_len: usize,", mname);
    }
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(out, "    pub active_{}: {}State,", rname, cname);
                let _ = writeln!(out, "    pub ticks_{}: u64,", rname);
            }
        }
    } else {
        let _ = writeln!(out, "    pub active_state: {}State,", cname);
        let _ = writeln!(out, "    pub state_ticks: u64,");
    }
    let _ = writeln!(out, "    active: [bool; {}],", arr_len);
    let _ = writeln!(out, "    entered: [bool; {}],", arr_len);
    let _ = writeln!(out, "    exited: [bool; {}],", arr_len);
    let _ = writeln!(out, "    ticks: [u64; {}],", arr_len);
    let _ = writeln!(out, "    elapsed: [f64; {}],", arr_len);
    let _ = writeln!(out, "    event_counts: [[u64; {}]; {}],", ev_arr_len, arr_len);
    let _ = writeln!(out, "    history: [i32; {}],", arr_len);
    for &dh_id in &meta.deep_history_parents {
        let _ = writeln!(out, "    deep_history_{}: [bool; {}],", dh_id, arr_len);
    }
    let _ = writeln!(out, "    pub dt: f64,");
    let _ = writeln!(out, "    pending_events: Vec<({}Event, Option<{}State>)>,", cname, cname);
    let _ = writeln!(out, "}}\n");

    // Impl
    let _ = writeln!(out, "impl {} {{", cname);
    let _ = writeln!(out, "    pub fn new() -> Self {{");
    let _ = writeln!(out, "        let mut inst = Self {{");
    for sym in &chart.symbols {
        let sname = meta.sym_field(&sym.name);
        if let Some(len) = sym.array_len {
            let v = fmt_val(sym.initial_value, sym.data_type);
            let _ = writeln!(out, "            {}: [{}; {}],", sname, v, len);
        } else if let Some(ref st_name) = sym.struct_type {
            let st_r = format!("{}{}", cname, meta.struct_type(st_name));
            let _ = writeln!(out, "            {}: {}::default(),", sname, st_r);
            let _ = writeln!(out, "            prev_{}: {}::default(),", sname, st_r);
        } else {
            let v = fmt_val(sym.initial_value, sym.data_type);
            let _ = writeln!(out, "            {}: {},", sname, v);
            let _ = writeln!(out, "            prev_{}: {},", sname, v);
        }
    }
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let def_val = fmt_val(msg.data_type.default_value(), msg.data_type);
        let _ = writeln!(out, "            msg_{}_buf: [{}; {}],", mname, def_val, cap);
        let _ = writeln!(out, "            msg_{}_head: 0,", mname);
        let _ = writeln!(out, "            msg_{}_len: 0,", mname);
    }
    let fallback_variant = chart
        .states
        .first()
        .map(|s| meta.r_variant(s.id))
        .unwrap_or("Empty");
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(
                    out,
                    "            active_{}: {}State::{},",
                    rname,
                    cname,
                    meta.r_variant(r.id)
                );
                let _ = writeln!(out, "            ticks_{}: 0,", rname);
            }
        }
    } else {
        let _ = writeln!(
            out,
            "            active_state: {}State::{},",
            cname, fallback_variant
        );
        let _ = writeln!(out, "            state_ticks: 0,");
    }
    let _ = writeln!(out, "            active: [false; {}],", arr_len);
    let _ = writeln!(out, "            entered: [false; {}],", arr_len);
    let _ = writeln!(out, "            exited: [false; {}],", arr_len);
    let _ = writeln!(out, "            ticks: [0; {}],", arr_len);
    let _ = writeln!(out, "            elapsed: [0.0; {}],", arr_len);
    let _ = writeln!(out, "            event_counts: [[0; {}]; {}],", ev_arr_len, arr_len);
    let _ = writeln!(out, "            history: [-1; {}],", arr_len);
    for &dh_id in &meta.deep_history_parents {
        let _ = writeln!(out, "            deep_history_{}: [false; {}],", dh_id, arr_len);
    }
    let _ = writeln!(out, "            dt: 0.5,");
    let _ = writeln!(out, "            pending_events: Vec::new(),");
    let _ = writeln!(out, "        }};");
    let _ = writeln!(out, "        inst.init_chart();");
    let _ = writeln!(out, "        inst");
    let _ = writeln!(out, "    }}\n");

    // init_chart
    let _ = writeln!(out, "    fn init_chart(&mut self) {{");
    if !chart.states.is_empty() {
        let _ = writeln!(out, "        self.enter_container_root(false);");
    }
    let _ = writeln!(out, "        self.drain_pending_events();");
    for sym in &chart.symbols {
        if sym.array_len.is_some() {
            continue;
        }
        let sname = meta.sym_field(&sym.name);
        let _ = writeln!(out, "        self.prev_{} = self.{};", sname, sname);
    }
    let _ = writeln!(out, "    }}\n");

    // is_active helper
    let _ = writeln!(out, "    pub fn is_active(&self, state: {}State) -> bool {{", cname);
    let _ = writeln!(out, "        match state {{");
    if chart.states.is_empty() {
        let _ = writeln!(out, "            {}State::Empty => false,", cname);
    } else {
        for st in &chart.states {
            let _ = writeln!(
                out,
                "            {}State::{} => self.active[{}],",
                cname,
                meta.r_variant(st.id),
                meta.idx(st.id)
            );
        }
    }
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "    }}\n");

    // Message ring-buffer helpers
    for msg in &chart.messages {
        let mname = sanitize_ident(&msg.name);
        let rt = rust_type(msg.data_type);
        let cap = if msg.queue_capacity == 0 { 16 } else { msg.queue_capacity };
        let def_val = fmt_val(msg.data_type.default_value(), msg.data_type);

        let _ = writeln!(out, "    pub fn send_msg_{}(&mut self, val: {}) {{", mname, rt);
        let _ = writeln!(
            out,
            "        if self.msg_{}_len >= {} {{ self.msg_{}_head = (self.msg_{}_head + 1) % {}; self.msg_{}_len -= 1; }}",
            mname, cap, mname, mname, cap, mname
        );
        let _ = writeln!(
            out,
            "        let slot = (self.msg_{}_head + self.msg_{}_len) % {};",
            mname, mname, cap
        );
        let _ = writeln!(out, "        self.msg_{}_buf[slot] = val;", mname);
        let _ = writeln!(out, "        self.msg_{}_len += 1;", mname);
        let _ = writeln!(out, "    }}");

        let _ = writeln!(out, "    pub fn receive_{}(&mut self) -> {} {{", mname, rt);
        let _ = writeln!(out, "        if self.msg_{}_len == 0 {{ return {}; }}", mname, def_val);
        let _ = writeln!(out, "        let v = self.msg_{}_buf[self.msg_{}_head];", mname, mname);
        let _ = writeln!(out, "        self.msg_{}_head = (self.msg_{}_head + 1) % {};", mname, mname, cap);
        let _ = writeln!(out, "        self.msg_{}_len -= 1;", mname);
        let _ = writeln!(out, "        v");
        let _ = writeln!(out, "    }}");

        let _ = writeln!(out, "    pub fn peek_{}(&self) -> {} {{", mname, rt);
        let _ = writeln!(
            out,
            "        if self.msg_{}_len == 0 {{ {} }} else {{ self.msg_{}_buf[self.msg_{}_head] }}",
            mname, def_val, mname, mname
        );
        let _ = writeln!(out, "    }}");

        let _ = writeln!(out, "    pub fn discard_{}(&mut self) -> bool {{", mname);
        let _ = writeln!(out, "        if self.msg_{}_len == 0 {{ return false; }}", mname);
        let _ = writeln!(out, "        self.msg_{}_head = (self.msg_{}_head + 1) % {};", mname, mname, cap);
        let _ = writeln!(out, "        self.msg_{}_len -= 1;", mname);
        let _ = writeln!(out, "        true");
        let _ = writeln!(out, "    }}");

        let _ = writeln!(
            out,
            "    pub fn length_{}(&self) -> i64 {{ self.msg_{}_len as i64 }}",
            mname, mname
        );
        let _ = writeln!(
            out,
            "    pub fn has_msg_{}(&self) -> bool {{ self.msg_{}_len > 0 }}\n",
            mname, mname
        );
    }

    // Chart functions
    for f in &chart.functions {
        let mut params_r = vec!["&mut self".to_string()];
        let (disambiguated_params, fn_ctx) = build_fn_ctx(f);
        for (ident, ptype) in &disambiguated_params {
            params_r.push(format!("mut {}: {}", ident, rust_type(*ptype)));
        }
        let rt = rust_type(f.return_type);
        let def_ret = fmt_val(f.return_type.default_value(), f.return_type);
        let _ = writeln!(
            out,
            "    fn fn_{}({}) -> {} {{",
            sanitize_ident(&f.name),
            params_r.join(", "),
            rt
        );
        let _ = writeln!(out, "        let mut result: {} = {};", rt, def_ret);
        if let Ok(stmts) = parse_stmts(&f.body) {
            out.push_str(&fmt_stmts_rust_impl(
                &stmts,
                chart,
                &meta,
                None,
                false,
                "        ",
                Some(&fn_ctx),
                true,
            ));
        }
        let _ = writeln!(out, "        result");
        let _ = writeln!(out, "    }}\n");
    }

    // Truth table methods
    for tt in &chart.truth_tables {
        let tt_name = sanitize_ident(&tt.name);
        let _ = writeln!(out, "    fn {}(&mut self) {{", tt_name);
        for (i, dec) in tt.decisions.iter().enumerate() {
            let cond_parts: Vec<String> = tt
                .conditions
                .iter()
                .enumerate()
                .filter_map(|(r, c)| {
                    let cell = dec.cells.get(r).copied().unwrap_or(TtCell::DontCare);
                    let expr_s = match crate::lang::parse_expr(&c.expression) {
                        Ok(e) => {
                            let t = infer_rust_type(&e, chart);
                            let s = fmt_expr_rust(&e, chart, &meta, None, false);
                            cast_rust_expr(s, t, DataType::Bool)
                        }
                        Err(_) => "false".to_string(),
                    };
                    match cell {
                        TtCell::True => Some(format!("({})", expr_s)),
                        TtCell::False => Some(format!("!({})", expr_s)),
                        TtCell::DontCare => None,
                    }
                })
                .collect();
            let kw = if i == 0 { "if" } else { "else if" };
            let cond_str = if cond_parts.is_empty() {
                "true".to_string()
            } else {
                cond_parts.join(" && ")
            };
            let _ = writeln!(out, "        {} {} {{", kw, cond_str);
            if let Some(act) = tt.actions.get(dec.action_index) {
                if let Ok(stmts) = parse_stmts(&act.statements) {
                    out.push_str(&fmt_stmts_rust(&stmts, chart, &meta, None, false, "            "));
                }
            }
            let _ = writeln!(out, "        }}");
        }
        let _ = writeln!(out, "    }}\n");
    }

    // Enter single / Exit single / Enter container / Exit descendants
    for st in &chart.states {
        let idx = meta.idx(st.id);
        let _ = writeln!(out, "    fn enter_single_{}(&mut self) {{", st.id);
        let _ = writeln!(out, "        if self.active[{}] {{ return; }}", idx);
        let _ = writeln!(out, "        self.active[{}] = true;", idx);
        let _ = writeln!(out, "        self.entered[{}] = true;", idx);
        let _ = writeln!(out, "        self.ticks[{}] = 0;", idx);
        let _ = writeln!(out, "        self.elapsed[{}] = 0.0;", idx);
        let _ = writeln!(out, "        self.event_counts[{}] = [0; {}];", idx, ev_arr_len);
        if meta.is_parallel && !meta.roots.is_empty() {
            if let Some(&rid) = meta.root_of.get(&st.id) {
                if let Some(r) = chart.state(rid) {
                    let rname = sanitize_ident(&r.name).to_lowercase();
                    let _ = writeln!(
                        out,
                        "        self.active_{} = {}State::{};",
                        rname,
                        cname,
                        meta.r_variant(st.id)
                    );
                    let _ = writeln!(out, "        self.ticks_{} = 0;", rname);
                }
            }
        } else {
            let _ = writeln!(
                out,
                "        self.active_state = {}State::{};",
                cname,
                meta.r_variant(st.id)
            );
            let _ = writeln!(out, "        self.state_ticks = 0;");
        }
        if let Some(parsed) = meta.state_actions.get(&st.id) {
            if !parsed.entry.is_empty() {
                out.push_str(&fmt_stmts_rust(&parsed.entry, chart, &meta, Some(idx), false, "        "));
            }
        }
        let _ = writeln!(out, "    }}\n");

        let _ = writeln!(out, "    fn exit_single_{}(&mut self) {{", st.id);
        let _ = writeln!(out, "        if !self.active[{}] {{ return; }}", idx);
        let _ = writeln!(out, "        self.active[{}] = false;", idx);
        let _ = writeln!(out, "        self.exited[{}] = true;", idx);
        if let Some(parsed) = meta.state_actions.get(&st.id) {
            if !parsed.exit.is_empty() {
                out.push_str(&fmt_stmts_rust(&parsed.exit, chart, &meta, Some(idx), false, "        "));
            }
        }
        let _ = writeln!(out, "        self.ticks[{}] = 0;", idx);
        let _ = writeln!(out, "        self.elapsed[{}] = 0.0;", idx);
        let _ = writeln!(out, "        self.event_counts[{}] = [0; {}];", idx, ev_arr_len);
        let _ = writeln!(out, "    }}\n");

        if !chart.children_of(Some(st.id)).is_empty() {
            emit_rust_exit_descendants(&mut out, chart, &meta, Some(st.id));
            emit_rust_enter_container(&mut out, chart, &meta, Some(st.id));
        }
    }

    if !chart.states.is_empty() {
        emit_rust_exit_descendants(&mut out, chart, &meta, None);
        emit_rust_enter_container(&mut out, chart, &meta, None);
    }

    // Step state methods
    for st in &chart.states {
        emit_rust_step_state(&mut out, chart, &meta, st);
    }

    // drain_pending_events()
    let _ = writeln!(out, "    fn drain_pending_events(&mut self) {{");
    let _ = writeln!(out, "        let mut broadcasts = 0;");
    let _ = writeln!(out, "        while !self.pending_events.is_empty() && broadcasts < 8 {{");
    let _ = writeln!(out, "            let (ev, target) = self.pending_events.remove(0);");
    let _ = writeln!(out, "            broadcasts += 1;");
    let _ = writeln!(out, "            match target {{");
    let _ = writeln!(out, "                None => self.step_pass(Some(ev)),");
    let _ = writeln!(out, "                Some(t) => self.step_targeted(Some(ev), t),");
    let _ = writeln!(out, "            }}");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "        self.pending_events.clear();");
    let _ = writeln!(out, "    }}\n");

    // step()
    let _ = writeln!(out, "    pub fn step(&mut self, event: Option<{}Event>) {{", cname);
    if n_states > 0 {
        let _ = writeln!(out, "        for i in 0..{} {{", n_states);
        let _ = writeln!(out, "            self.entered[i] = false;");
        let _ = writeln!(out, "            self.exited[i] = false;");
        let _ = writeln!(out, "            if self.active[i] {{");
        let _ = writeln!(out, "                self.ticks[i] += 1;");
        let _ = writeln!(out, "                self.elapsed[i] += self.dt;");
        let _ = writeln!(out, "            }}");
        let _ = writeln!(out, "        }}");
    }
    if meta.is_parallel && !meta.roots.is_empty() {
        for rid in &meta.roots {
            if let Some(r) = chart.state(*rid) {
                let rname = sanitize_ident(&r.name).to_lowercase();
                let _ = writeln!(out, "        self.ticks_{} += 1;", rname);
            }
        }
    } else {
        let _ = writeln!(out, "        self.state_ticks += 1;");
    }
    let _ = writeln!(out, "        self.step_pass(event);");
    let _ = writeln!(out, "        self.drain_pending_events();");
    for sym in &chart.symbols {
        if sym.array_len.is_some() {
            continue;
        }
        let sname = meta.sym_field(&sym.name);
        let _ = writeln!(out, "        self.prev_{} = self.{};", sname, sname);
    }
    let _ = writeln!(out, "    }}\n");

    // step_targeted()
    let _ = writeln!(
        out,
        "    fn step_targeted(&mut self, event: Option<{}Event>, target: {}State) {{",
        cname, cname
    );
    let _ = writeln!(out, "        match target {{");
    if chart.states.is_empty() {
        let _ = writeln!(out, "            {}State::Empty => {{}}", cname);
    } else {
        for st in &chart.states {
            let s_idx = meta.idx(st.id);
            let _ = writeln!(
                out,
                "            {}State::{} => {{ if self.active[{}] {{ self.step_state_{}(event); }} }}",
                cname,
                meta.r_variant(st.id),
                s_idx,
                st.id
            );
        }
    }
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "    }}\n");

    // step_pass()
    let _ = writeln!(out, "    fn step_pass(&mut self, event: Option<{}Event>) {{", cname);
    if !chart.states.is_empty() {
        if meta.is_parallel {
            for &rid in &meta.roots {
                let r_idx = meta.idx(rid);
                let _ = writeln!(
                    out,
                    "        if self.active[{}] {{ self.step_state_{}(event); }}",
                    r_idx, rid
                );
            }
        } else {
            for (i, &rid) in meta.roots.iter().enumerate() {
                let r_idx = meta.idx(rid);
                let kw = if i == 0 { "if" } else { "else if" };
                let _ = writeln!(
                    out,
                    "        {} self.active[{}] {{ self.step_state_{}(event); }}",
                    kw, r_idx, rid
                );
            }
        }
    }
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{JunctionNode, Rect, StateNode, Symbol, SymbolScope, Transition, Vec2};
    use crate::presets::all_presets;
    use std::process::Command;

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("HVAC Thermostat"), "hvac_thermostat");
        assert_eq!(sanitize_filename("foo__bar!!baz"), "foo_bar_baz");
        assert_eq!(sanitize_filename("___"), "chart");
        assert_eq!(sanitize_filename(""), "chart");
        assert_eq!(sanitize_filename("Auto_Transmission_v2"), "auto_transmission_v2");
    }

    #[test]
    fn test_duplicate_state_names_disambiguated() {
        let mut chart = Chart::blank();
        let s1 = chart.alloc_id();
        let s2 = chart.alloc_id();
        chart.states.push(StateNode {
            id: s1,
            name: "Idle".into(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s2,
            name: "Idle".into(),
            parent: None,
            rect: Rect::new(150.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });

        let rs = generate_rust(&chart);
        assert!(rs.contains(&format!("Idle_{}", s1)));
        assert!(rs.contains(&format!("Idle_{}", s2)));

        let c = generate_c(&chart);
        assert!(c.contains(&format!("IDLE_{}", s1)));
        assert!(c.contains(&format!("IDLE_{}", s2)));
    }

    #[test]
    fn test_presets_compile_with_rustc_and_c99() {
        let tmp_dir = std::env::temp_dir();
        let mut charts = all_presets();
        charts.push(Chart::blank());

        for chart in &charts {
            let fname = sanitize_filename(&chart.name);
            let rs_path = tmp_dir.join(format!("sf_test_{}_{}.rs", fname, std::process::id()));
            let rlib_path = tmp_dir.join(format!("lib_sf_test_{}_{}.rlib", fname, std::process::id()));
            let rs_code = generate_rust(chart);
            std::fs::write(&rs_path, &rs_code).expect("write rs");

            let out = Command::new("rustc")
                .arg("--crate-type")
                .arg("lib")
                .arg("-o")
                .arg(&rlib_path)
                .arg(&rs_path)
                .output()
                .expect("run rustc");
            let _ = std::fs::remove_file(&rs_path);
            let _ = std::fs::remove_file(&rlib_path);
            assert!(
                out.status.success(),
                "rustc failed for '{}':\n{}\n---CODE---\n{}",
                chart.name,
                String::from_utf8_lossy(&out.stderr),
                rs_code
            );

            let c_path = tmp_dir.join(format!("sf_test_{}_{}.c", fname, std::process::id()));
            let obj_path = tmp_dir.join(format!("sf_test_{}_{}.o", fname, std::process::id()));
            let c_code = generate_c(chart);
            compile_c99_check(&c_path, &obj_path, &chart.name, &c_code);
        }
    }

    fn compile_c99_check(c_path: &std::path::Path, obj_path: &std::path::Path, label: &str, c_code: &str) {
        use std::process::Command;

        std::fs::write(c_path, c_code).expect("write c");
        let mut ran = false;
        for compiler in ["cc", "clang", "gcc"] {
            if let Ok(c_out) = Command::new(compiler)
                .arg("-std=c99")
                .arg("-Wall")
                .arg("-Wextra")
                .arg("-c")
                .arg(c_path)
                .arg("-o")
                .arg(obj_path)
                .output()
            {
                let _ = std::fs::remove_file(c_path);
                let _ = std::fs::remove_file(obj_path);
                assert!(
                    c_out.status.success(),
                    "{} failed for '{}':\n{}\n---CODE---\n{}",
                    compiler,
                    label,
                    String::from_utf8_lossy(&c_out.stderr),
                    c_code
                );
                ran = true;
                break;
            }
        }
        if !ran && cfg!(target_os = "windows") {
            if let Ok(c_out) = Command::new("cl")
                .arg("/nologo")
                .arg("/TC")
                .arg("/c")
                .arg(c_path)
                .arg(format!("/Fo{}", obj_path.display()))
                .output()
            {
                let _ = std::fs::remove_file(c_path);
                let _ = std::fs::remove_file(obj_path);
                assert!(
                    c_out.status.success(),
                    "cl failed for '{}':\n{}\n---CODE---\n{}",
                    label,
                    String::from_utf8_lossy(&c_out.stderr),
                    c_code
                );
            }
        }
        let _ = std::fs::remove_file(c_path);
        let _ = std::fs::remove_file(obj_path);
    }

    #[test]
    fn test_advanced_features_compile_rust_and_c99() {
        let mut chart = Chart::blank();
        chart.name = "AdvancedTest".into();
        chart.events.push(crate::model::ChartEvent {
            name: "TICK_EV".into(),
            description: String::new(),
        });
        chart.symbols.push(Symbol {
            name: "fval".into(),
            scope: SymbolScope::Local,
            data_type: DataType::Float,
            initial_value: Value::Float(1.5),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "ival".into(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(2),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "bval".into(),
            scope: SymbolScope::Local,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });

        let s_a = chart.alloc_id();
        let s_b = chart.alloc_id();
        let j_dh = chart.alloc_id();
        let j_conn = chart.alloc_id();
        chart.states.push(StateNode {
            id: s_a,
            name: "Alpha".into(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 200.0, 200.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: fval++; ival++; bval = fval > 1;\nduring: fval = clamp(sin(fval) + min(ival, 3) + max(bval, 0), -1.0, 2.0);\non TICK_EV: ival = elapsed(tick);\non every(2, tick): ival++;".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s_b,
            name: "Beta".into(),
            parent: None,
            rect: Rect::new(300.0, 0.0, 200.0, 200.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: fval = floor(sqrt(abs(fval))) + ceil(cos(0.0));\non after(1, tick): send(TICK_EV, Alpha);".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let s_a1 = chart.alloc_id();
        chart.states.push(StateNode {
            id: s_a1,
            name: "AlphaSub".into(),
            parent: Some(s_a),
            rect: Rect::new(20.0, 40.0, 80.0, 60.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.junctions.push(JunctionNode {
            id: j_dh,
            parent: Some(s_a),
            pos: Vec2::new(20.0, 20.0),
            kind: JunctionKind::DeepHistory,
        });
        chart.junctions.push(JunctionNode {
            id: j_conn,
            parent: None,
            pos: Vec2::new(250.0, 50.0),
            kind: JunctionKind::Connective,
        });
        let t1 = chart.alloc_id();
        let t2 = chart.alloc_id();
        let t_inner = chart.alloc_id();
        chart.transitions.push(Transition {
            id: t1,
            source: Some(Endpoint::State(s_a)),
            target: Endpoint::Junction(j_conn),
            label: "[after(1.0, sec) && in(Alpha) && hasChanged(ival) && !exit(Beta)] { ival += fval; }".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t2,
            source: Some(Endpoint::Junction(j_conn)),
            target: Endpoint::State(s_b),
            label: "[every(2, tick) || at(3, tick) || before(5, sec) || after(3, TICK_EV) || enter(Alpha)] / { bval = 1; }".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t_inner,
            source: Some(Endpoint::State(s_a)),
            target: Endpoint::State(s_a1),
            label: "TICK_EV [every(2, TICK_EV)] / { ival += 10; }".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: true,
            breakpoint: false,
        });

        let tmp_dir = std::env::temp_dir();
        let rs_path = tmp_dir.join(format!("sf_adv_{}.rs", std::process::id()));
        let rlib_path = tmp_dir.join(format!("lib_sf_adv_{}.rlib", std::process::id()));
        let rs_code = generate_rust(&chart);
        std::fs::write(&rs_path, &rs_code).expect("write rs");
        let out = Command::new("rustc")
            .arg("--crate-type")
            .arg("lib")
            .arg("-o")
            .arg(&rlib_path)
            .arg(&rs_path)
            .output()
            .expect("run rustc");
        let _ = std::fs::remove_file(&rs_path);
        let _ = std::fs::remove_file(&rlib_path);
        assert!(
            out.status.success(),
            "rustc failed:\n{}\n---CODE---\n{}",
            String::from_utf8_lossy(&out.stderr),
            rs_code
        );

        let c_path = tmp_dir.join(format!("sf_adv_{}.c", std::process::id()));
        let obj_path = tmp_dir.join(format!("sf_adv_{}.o", std::process::id()));
        let c_code = generate_c(&chart);
        compile_c99_check(&c_path, &obj_path, "AdversarialAdv", &c_code);
    }

    #[test]
    fn test_adversarial_codegen_fixes() {
        let mut chart = Chart::blank();
        chart.name = "AdversarialTest".into();
        chart.events.push(crate::model::ChartEvent {
            name: "EV".into(),
            description: String::new(),
        });

        // 8. Colliding symbol names
        for (name, dt, init) in [
            ("active", DataType::Int, Value::Int(1)),
            ("dt", DataType::Float, Value::Float(2.0)),
            ("ticks", DataType::Int, Value::Int(3)),
            ("elapsed", DataType::Float, Value::Float(0.0)),
            ("history", DataType::Int, Value::Int(0)),
            ("entered", DataType::Bool, Value::Bool(false)),
            ("exited", DataType::Bool, Value::Bool(false)),
        ] {
            chart.symbols.push(Symbol {
                name: name.into(),
                scope: SymbolScope::Local,
                data_type: dt,
                initial_value: init,
                min: None,
                max: None,
                array_len: None,
                struct_type: None,
            });
        }

        // 1. Parallel superstate P with regions R1 (containing R1Sub) and R2 (containing R2Sub)
        let s_out = chart.alloc_id();
        let s_p = chart.alloc_id();
        let s_r1 = chart.alloc_id();
        let s_r1_sub = chart.alloc_id();
        let s_r2 = chart.alloc_id();
        let s_r2_sub = chart.alloc_id();
        // 2. Composite state C with History junction
        let s_c = chart.alloc_id();
        let s_c1 = chart.alloc_id();
        let j_hist = chart.alloc_id();

        let mk_state = |id, name: &str, parent, decomp, order, acts: &str| StateNode {
            id,
            name: name.into(),
            parent,
            rect: Rect::new(0.0, 0.0, 100.0, 80.0),
            decomposition: decomp,
            execution_order: order,
            actions_text: acts.into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        };

        chart.states.push(mk_state(
            s_out,
            "Outside",
            None,
            Decomposition::Exclusive,
            1,
            "during: dt /= 0.0; ticks /= 0;",
        ));
        chart.states.push(mk_state(s_p, "Par", None, Decomposition::Parallel, 2, ""));
        chart.states.push(mk_state(s_r1, "R1", Some(s_p), Decomposition::Exclusive, 1, ""));
        chart.states.push(mk_state(s_r1_sub, "R1Sub", Some(s_r1), Decomposition::Exclusive, 1, ""));
        chart.states.push(mk_state(s_r2, "R2", Some(s_p), Decomposition::Exclusive, 2, ""));
        chart.states.push(mk_state(s_r2_sub, "R2Sub", Some(s_r2), Decomposition::Exclusive, 1, ""));
        chart.states.push(mk_state(s_c, "Comp", None, Decomposition::Exclusive, 3, ""));
        chart.states.push(mk_state(s_c1, "CompSub", Some(s_c), Decomposition::Exclusive, 1, ""));
        chart.junctions.push(JunctionNode {
            id: j_hist,
            parent: Some(s_c),
            pos: Vec2::new(10.0, 10.0),
            kind: JunctionKind::History,
        });

        let mk_tr = |id, src, dst, label: &str, is_inner| Transition {
            id,
            source: Some(src),
            target: dst,
            label: label.into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner,
            breakpoint: false,
        };

        // Outside -> R1Sub (enters Par, R1, R1Sub, and parallel sibling R2!)
        let t_par = chart.alloc_id();
        chart.transitions.push(mk_tr(
            t_par,
            Endpoint::State(s_out),
            Endpoint::State(s_r1_sub),
            "[every(2, EV) || at(2, EV) || at(1.0, sec)]",
            false,
        ));
        // Outside -> History junction in Comp
        let t_hist = chart.alloc_id();
        chart.transitions.push(mk_tr(
            t_hist,
            Endpoint::State(s_out),
            Endpoint::Junction(j_hist),
            "[after(3, UNDECLARED) || every(-1.0, tick)]",
            false,
        ));
        // Inner transition from Comp targeting non-descendant Outside
        let t_inner_non_desc = chart.alloc_id();
        chart.transitions.push(mk_tr(
            t_inner_non_desc,
            Endpoint::State(s_c),
            Endpoint::State(s_out),
            "EV",
            true,
        ));

        let rs_code = generate_rust(&chart);
        let c_code = generate_c(&chart);

        // 1. Parallel sibling R2 entered on transition to R1Sub
        assert!(rs_code.contains(&format!("self.enter_single_{}();", s_r2)));
        assert!(rs_code.contains(&format!("self.enter_container_{}(true);", s_r2)));
        assert!(c_code.contains(&format!("_enter_single_{}(self);", s_r2)));
        assert!(c_code.contains(&format!("_enter_container_{}(self, true);", s_r2)));

        // 2. History junction resolves to parent Comp
        assert!(rs_code.contains(&format!("self.enter_single_{}();", s_c)));
        assert!(rs_code.contains(&format!("self.enter_container_{}(true);", s_c)));
        assert!(c_code.contains(&format!("_enter_single_{}(self);", s_c)));
        assert!(c_code.contains(&format!("_enter_container_{}(self, true);", s_c)));

        // 3. Inner transition targeting non-descendant exits root, not just Comp's descendants
        assert!(rs_code.contains("self.exit_descendants_root();"));
        assert!(c_code.contains("_exit_descendants_root(self);"));

        // 4. every(2, EV) and at(2, EV) require active event
        assert!(rs_code.contains("event == Some(AdversarialTestEvent::EV) && { let _n = (2);"));
        assert!(c_code.contains("event == AdversarialTest_EVENT_EV &&"));

        // 5. Mod and DivSet zero-divisor guards
        let mod_expr = Expr::Binary {
            op: BinOp::Mod,
            lhs: Box::new(Expr::Ident("active".into())),
            rhs: Box::new(Expr::Int(0)),
        };
        let meta = CodegenMeta::new(&chart);
        let mod_rs = fmt_expr_rust(&mod_expr, &chart, &meta, Some(0), true);
        let mod_c = fmt_expr_c(&mod_expr, &chart, &meta, Some(0), true);
        assert!(mod_rs.contains("checked_rem(_r)"));
        assert!(rs_code.contains("checked_div(_d)"));
        assert!(mod_c.contains("== 0 ? (int64_t)0 :"));
        assert!(c_code.contains("fabs(_d) < 1e-12"));

        // 6. at(1.0, sec) crossing semantics
        assert!(rs_code.contains("- self.dt) < _t"));
        assert!(c_code.contains("- self->dt) < (double)("));

        // 7. Undeclared event & negative float guard in C99
        assert!(rs_code.contains("(false || ("));
        assert!(c_code.contains("(false || ("));
        assert!(c_code.contains("(double)((-1.0000)) > 0.0 && (uint64_t)((-1.0000)) > 0"));

        // 8. Compile both with rustc and cc -std=c99 -Wall -Wextra
        let tmp_dir = std::env::temp_dir();
        let rs_path = tmp_dir.join(format!("sf_adv_fix_{}.rs", std::process::id()));
        let rlib_path = tmp_dir.join(format!("lib_sf_adv_fix_{}.rlib", std::process::id()));
        std::fs::write(&rs_path, &rs_code).expect("write rs");
        let out = Command::new("rustc")
            .arg("--crate-type")
            .arg("lib")
            .arg("-o")
            .arg(&rlib_path)
            .arg(&rs_path)
            .output()
            .expect("run rustc");
        let _ = std::fs::remove_file(&rs_path);
        let _ = std::fs::remove_file(&rlib_path);
        assert!(
            out.status.success(),
            "rustc failed:\n{}\n---CODE---\n{}",
            String::from_utf8_lossy(&out.stderr),
            rs_code
        );

        let c_path = tmp_dir.join(format!("sf_adv_fix_{}.c", std::process::id()));
        let obj_path = tmp_dir.join(format!("sf_adv_fix_{}.o", std::process::id()));
        compile_c99_check(&c_path, &obj_path, "AdversarialFixes", &c_code);
    }

    fn run_parity_for_chart(chart: &Chart, scenario: &crate::model::TestScenario) {
        use crate::settings::AppSettings;
        use crate::sim::SimState;

        let meta = CodegenMeta::new(chart);
        let cname = &meta.cname;

        // Collect scalar symbols (sorted by name for deterministic comparison)
        let scalar_syms: Vec<&Symbol> = chart
            .symbols
            .iter()
            .filter(|s| s.array_len.is_none() && s.struct_type.is_none())
            .collect();
        let array_syms: Vec<&Symbol> = chart
            .symbols
            .iter()
            .filter(|s| s.array_len.is_some())
            .collect();
        let struct_syms: Vec<(&Symbol, &crate::model::StructDef)> = chart
            .symbols
            .iter()
            .filter_map(|s| {
                s.struct_type
                    .as_ref()
                    .and_then(|sn| chart.struct_by_name(sn))
                    .map(|sd| (s, sd))
            })
            .collect();

        let format_sim_line = |tick: u64, sim: &SimState| -> String {
            let mut active_names: Vec<String> = chart
                .states
                .iter()
                .filter(|st| sim.active_states.contains(&st.id))
                .map(|st| st.name.clone())
                .collect();
            active_names.sort();

            let mut vars_parts = Vec::new();
            for sym in &scalar_syms {
                let v = sim.vars.get(&sym.name).copied().unwrap_or_else(|| sym.initial_value);
                let s = match sym.data_type {
                    DataType::Float => {
                        let mut f = v.as_f64();
                        if f.abs() < 0.00005 {
                            f = 0.0;
                        }
                        format!("{}={:.4}", sym.name, f)
                    }
                    DataType::Int => format!("{}={}", sym.name, v.as_i64()),
                    DataType::Bool => format!("{}={}", sym.name, if v.as_bool() { 1 } else { 0 }),
                };
                vars_parts.push(s);
            }
            for sym in &array_syms {
                let len = sym.array_len.unwrap_or(0);
                let arr = sim.arrays.get(&sym.name);
                for i in 0..len {
                    let v = arr
                        .and_then(|a| a.get(i))
                        .copied()
                        .unwrap_or_else(|| sym.initial_value);
                    let s = match sym.data_type {
                        DataType::Float => {
                            let mut f = v.as_f64();
                            if f.abs() < 0.00005 {
                                f = 0.0;
                            }
                            format!("{}[{}]={:.4}", sym.name, i, f)
                        }
                        DataType::Int => format!("{}[{}]={}", sym.name, i, v.as_i64()),
                        DataType::Bool => {
                            format!("{}[{}]={}", sym.name, i, if v.as_bool() { 1 } else { 0 })
                        }
                    };
                    vars_parts.push(s);
                }
            }
            for (sym, sdef) in &struct_syms {
                for (fname, fdt) in &sdef.fields {
                    let key = format!("{}.{}", sym.name, fname);
                    let v = sim
                        .vars
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| fdt.default_value());
                    let s = match fdt {
                        DataType::Float => {
                            let mut f = v.as_f64();
                            if f.abs() < 0.00005 {
                                f = 0.0;
                            }
                            format!("{}={:.4}", key, f)
                        }
                        DataType::Int => format!("{}={}", key, v.as_i64()),
                        DataType::Bool => format!("{}={}", key, if v.as_bool() { 1 } else { 0 }),
                    };
                    vars_parts.push(s);
                }
            }
            format!(
                "TICK {}|ACTIVE={}|VARS={}",
                tick,
                active_names.join(","),
                vars_parts.join(",")
            )
        };

        // 1. Run SimState
        let mut sim = SimState::default();
        sim.apply_settings(&AppSettings::default());
        sim.init(chart);
        let mut expected_lines = vec![format_sim_line(0, &sim)];
        for tick in 1..=scenario.duration_ticks {
            let mut ev_name: Option<String> = None;
            for step in scenario.steps.iter().filter(|s| s.tick == tick) {
                for (name, val) in &step.set_vars {
                    let coerced = if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *name) {
                        val.coerce_to(sym.data_type)
                    } else {
                        *val
                    };
                    sim.vars.insert(name.clone(), coerced);
                }
                if let Some(ev) = &step.fire_event {
                    if !ev.trim().is_empty() {
                        ev_name = Some(ev.clone());
                    }
                }
            }
            sim.step(chart, ev_name.as_deref());
            expected_lines.push(format_sim_line(tick, &sim));
        }

        // 2. Build and run Rust binary
        let mut rs_driver = generate_rust(chart);
        let _ = writeln!(rs_driver, "\nfn print_state(tick: u64, c: &{}) {{", cname);
        let _ = writeln!(rs_driver, "    let mut act: Vec<&str> = Vec::new();");
        for st in &chart.states {
            let _ = writeln!(
                rs_driver,
                "    if c.is_active({}State::{}) {{ act.push({:?}); }}",
                cname,
                meta.r_variant(st.id),
                st.name
            );
        }
        let _ = writeln!(rs_driver, "    act.sort();");
        let _ = writeln!(rs_driver, "    let mut vp: Vec<String> = Vec::new();");
        for sym in &scalar_syms {
            let sf = meta.sym_field(&sym.name);
            match sym.data_type {
                DataType::Float => {
                    let _ = writeln!(
                        rs_driver,
                        "    {{ let mut f = c.{}; if f.abs() < 0.00005 {{ f = 0.0; }} vp.push(format!(\"{}={{:.4}}\", f)); }}",
                        sf, sym.name
                    );
                }
                DataType::Int => {
                    let _ = writeln!(
                        rs_driver,
                        "    vp.push(format!(\"{}={{}}\", c.{}));",
                        sym.name, sf
                    );
                }
                DataType::Bool => {
                    let _ = writeln!(
                        rs_driver,
                        "    vp.push(format!(\"{}={{}}\", if c.{} {{ 1 }} else {{ 0 }}));",
                        sym.name, sf
                    );
                }
            }
        }
        for sym in &array_syms {
            let sf = meta.sym_field(&sym.name);
            let len = sym.array_len.unwrap_or(0);
            for i in 0..len {
                match sym.data_type {
                    DataType::Float => {
                        let _ = writeln!(
                            rs_driver,
                            "    {{ let mut f = c.{}[{}]; if f.abs() < 0.00005 {{ f = 0.0; }} vp.push(format!(\"{}[{}]={{:.4}}\", f)); }}",
                            sf, i, sym.name, i
                        );
                    }
                    DataType::Int => {
                        let _ = writeln!(
                            rs_driver,
                            "    vp.push(format!(\"{}[{}]={{}}\", c.{}[{}]));",
                            sym.name, i, sf, i
                        );
                    }
                    DataType::Bool => {
                        let _ = writeln!(
                            rs_driver,
                            "    vp.push(format!(\"{}[{}]={{}}\", if c.{}[{}] {{ 1 }} else {{ 0 }}));",
                            sym.name, i, sf, i
                        );
                    }
                }
            }
        }
        for (sym, sdef) in &struct_syms {
            let sf = meta.sym_field(&sym.name);
            for (fname, fdt) in &sdef.fields {
                let rfname = sanitize_ident(fname);
                let key = format!("{}.{}", sym.name, fname);
                match fdt {
                    DataType::Float => {
                        let _ = writeln!(
                            rs_driver,
                            "    {{ let mut f = c.{}.{}; if f.abs() < 0.00005 {{ f = 0.0; }} vp.push(format!(\"{}={{:.4}}\", f)); }}",
                            sf, rfname, key
                        );
                    }
                    DataType::Int => {
                        let _ = writeln!(
                            rs_driver,
                            "    vp.push(format!(\"{}={{}}\", c.{}.{}));",
                            key, sf, rfname
                        );
                    }
                    DataType::Bool => {
                        let _ = writeln!(
                            rs_driver,
                            "    vp.push(format!(\"{}={{}}\", if c.{}.{} {{ 1 }} else {{ 0 }}));",
                            key, sf, rfname
                        );
                    }
                }
            }
        }
        let _ = writeln!(
            rs_driver,
            "    println!(\"TICK {{}}|ACTIVE={{}}|VARS={{}}\", tick, act.join(\",\"), vp.join(\",\"));"
        );
        let _ = writeln!(rs_driver, "}}");
        let _ = writeln!(rs_driver, "fn main() {{");
        let _ = writeln!(rs_driver, "    let mut c = {}::new();", cname);
        let _ = writeln!(rs_driver, "    print_state(0, &c);");
        for tick in 1..=scenario.duration_ticks {
            let mut ev_expr = "None".to_string();
            for step in scenario.steps.iter().filter(|s| s.tick == tick) {
                for (name, val) in &step.set_vars {
                    if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                        let sf = meta.sym_field(name);
                        let vs = fmt_val(*val, sym.data_type);
                        let _ = writeln!(rs_driver, "    c.{} = {};", sf, vs);
                    }
                }
                if let Some(ev) = &step.fire_event {
                    if !ev.trim().is_empty() {
                        ev_expr = format!("Some({}Event::{})", cname, sanitize_ident(ev));
                    }
                }
            }
            let _ = writeln!(rs_driver, "    c.step({});", ev_expr);
            let _ = writeln!(rs_driver, "    print_state({}, &c);", tick);
        }
        let _ = writeln!(rs_driver, "}}");

        let tmp_dir = std::env::temp_dir();
        let tag = format!(
            "{}_{}_{}",
            sanitize_filename(&chart.name),
            sanitize_filename(&scenario.name),
            std::process::id()
        );
        let rs_path = tmp_dir.join(format!("sf_parity_{}.rs", tag));
        let rs_bin = tmp_dir.join(format!(
            "sf_parity_rs_{}{}",
            tag,
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::write(&rs_path, &rs_driver).expect("write parity rs");
        let rs_compile = Command::new("rustc")
            .arg("-o")
            .arg(&rs_bin)
            .arg(&rs_path)
            .output()
            .expect("run rustc");
        let _ = std::fs::remove_file(&rs_path);
        assert!(
            rs_compile.status.success(),
            "rustc parity compile failed for '{}' / '{}':\n{}",
            chart.name,
            scenario.name,
            String::from_utf8_lossy(&rs_compile.stderr)
        );
        let rs_run = Command::new(&rs_bin).output().expect("exec rust binary");
        let _ = std::fs::remove_file(&rs_bin);
        if cfg!(target_os = "windows") {
            let _ = std::fs::remove_file(rs_bin.with_extension("pdb"));
        }
        assert!(rs_run.status.success(), "rust binary failed for '{}'", chart.name);
        let rs_stdout = String::from_utf8_lossy(&rs_run.stdout);
        let rs_lines: Vec<String> = rs_stdout.lines().map(String::from).collect();
        assert_eq!(
            rs_lines, expected_lines,
            "Rust parity mismatch for '{}' / '{}'",
            chart.name, scenario.name
        );

        // 3. Build and run C99 binary
        let mut c_driver = String::from("#include <stdio.h>\n#include <string.h>\n");
        c_driver.push_str(&generate_c(chart));
        let _ = writeln!(c_driver, "\nstatic void print_state(int tick, const {} *c) {{", cname);
        let _ = writeln!(c_driver, "    const char *act[{}]; int na = 0;", chart.states.len().max(1));
        for st in &chart.states {
            let _ = writeln!(
                c_driver,
                "    if (c->active[{}]) act[na++] = {:?};",
                meta.idx(st.id),
                st.name
            );
        }
        let _ = writeln!(
            c_driver,
            "    for (int i = 0; i < na; ++i) for (int j = i + 1; j < na; ++j) if (strcmp(act[i], act[j]) > 0) {{ const char *t = act[i]; act[i] = act[j]; act[j] = t; }}"
        );
        let _ = writeln!(c_driver, "    printf(\"TICK %d|ACTIVE=\", tick);");
        let _ = writeln!(c_driver, "    for (int i = 0; i < na; ++i) printf(\"%s%s\", i ? \",\" : \"\", act[i]);");
        let _ = writeln!(c_driver, "    printf(\"|VARS=\");");
        let mut first_var = true;
        let mut emit_sep = |out: &mut String| {
            if !first_var {
                let _ = writeln!(out, "    printf(\",\");");
            }
            first_var = false;
        };
        for sym in &scalar_syms {
            emit_sep(&mut c_driver);
            let sf = meta.sym_field(&sym.name);
            match sym.data_type {
                DataType::Float => {
                    let _ = writeln!(
                        c_driver,
                        "    {{ double f = c->{}; if (f > -0.00005 && f < 0.00005) f = 0.0; printf(\"{}=%.4f\", f); }}",
                        sf, sym.name
                    );
                }
                DataType::Int => {
                    let _ = writeln!(
                        c_driver,
                        "    printf(\"{}=%lld\", (long long)c->{});",
                        sym.name, sf
                    );
                }
                DataType::Bool => {
                    let _ = writeln!(
                        c_driver,
                        "    printf(\"{}=%d\", c->{} ? 1 : 0);",
                        sym.name, sf
                    );
                }
            }
        }
        for sym in &array_syms {
            let sf = meta.sym_field(&sym.name);
            let len = sym.array_len.unwrap_or(0);
            for i in 0..len {
                emit_sep(&mut c_driver);
                match sym.data_type {
                    DataType::Float => {
                        let _ = writeln!(
                            c_driver,
                            "    {{ double f = c->{}[{}]; if (f > -0.00005 && f < 0.00005) f = 0.0; printf(\"{}[{}]=%.4f\", f); }}",
                            sf, i, sym.name, i
                        );
                    }
                    DataType::Int => {
                        let _ = writeln!(
                            c_driver,
                            "    printf(\"{}[{}]=%lld\", (long long)c->{}[{}]);",
                            sym.name, i, sf, i
                        );
                    }
                    DataType::Bool => {
                        let _ = writeln!(
                            c_driver,
                            "    printf(\"{}[{}]=%d\", c->{}[{}] ? 1 : 0);",
                            sym.name, i, sf, i
                        );
                    }
                }
            }
        }
        for (sym, sdef) in &struct_syms {
            let sf = meta.sym_field(&sym.name);
            for (fname, fdt) in &sdef.fields {
                emit_sep(&mut c_driver);
                let cfname = sanitize_ident(fname);
                let key = format!("{}.{}", sym.name, fname);
                match fdt {
                    DataType::Float => {
                        let _ = writeln!(
                            c_driver,
                            "    {{ double f = c->{}.{}; if (f > -0.00005 && f < 0.00005) f = 0.0; printf(\"{}=%.4f\", f); }}",
                            sf, cfname, key
                        );
                    }
                    DataType::Int => {
                        let _ = writeln!(
                            c_driver,
                            "    printf(\"{}=%lld\", (long long)c->{}.{});",
                            key, sf, cfname
                        );
                    }
                    DataType::Bool => {
                        let _ = writeln!(
                            c_driver,
                            "    printf(\"{}=%d\", c->{}.{} ? 1 : 0);",
                            key, sf, cfname
                        );
                    }
                }
            }
        }
        let _ = writeln!(c_driver, "    printf(\"\\n\");");
        let _ = writeln!(c_driver, "}}");
        let _ = writeln!(c_driver, "int main(void) {{");
        let _ = writeln!(c_driver, "    {} c;", cname);
        let _ = writeln!(c_driver, "    {}_init(&c);", cname);
        let _ = writeln!(c_driver, "    print_state(0, &c);");
        for tick in 1..=scenario.duration_ticks {
            let mut ev_expr = format!("{}_EVENT_NONE", cname);
            for step in scenario.steps.iter().filter(|s| s.tick == tick) {
                for (name, val) in &step.set_vars {
                    if let Some(sym) = chart.symbols.iter().find(|s| s.name == *name) {
                        let sf = meta.sym_field(name);
                        let vs = fmt_val(*val, sym.data_type);
                        let _ = writeln!(c_driver, "    c.{} = {};", sf, vs);
                    }
                }
                if let Some(ev) = &step.fire_event {
                    if !ev.trim().is_empty() {
                        ev_expr = format!("{}_EVENT_{}", cname, sanitize_ident(ev).to_uppercase());
                    }
                }
            }
            let _ = writeln!(c_driver, "    {}_step(&c, {});", cname, ev_expr);
            let _ = writeln!(c_driver, "    print_state({}, &c);", tick);
        }
        let _ = writeln!(c_driver, "    return 0;");
        let _ = writeln!(c_driver, "}}");

        let c_path = tmp_dir.join(format!("sf_parity_{}.c", tag));
        let c_bin = tmp_dir.join(format!(
            "sf_parity_c_{}{}",
            tag,
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::write(&c_path, &c_driver).expect("write parity c");
        let mut c_compiled = false;
        for compiler in ["cc", "clang", "gcc"] {
            if let Ok(c_out) = Command::new(compiler)
                .arg("-std=c99")
                .arg("-Wall")
                .arg("-Wextra")
                .arg(&c_path)
                .arg("-lm")
                .arg("-o")
                .arg(&c_bin)
                .output()
            {
                let _ = std::fs::remove_file(&c_path);
                assert!(
                    c_out.status.success(),
                    "{} parity compile failed for '{}' / '{}':\n{}",
                    compiler,
                    chart.name,
                    scenario.name,
                    String::from_utf8_lossy(&c_out.stderr)
                );
                c_compiled = true;
                break;
            }
        }
        if !c_compiled && cfg!(target_os = "windows") {
            let obj_path = tmp_dir.join(format!("sf_parity_{}.obj", tag));
            if let Ok(c_out) = Command::new("cl")
                .arg("/nologo")
                .arg("/TC")
                .arg(&c_path)
                .arg(format!("/Fo{}", obj_path.display()))
                .arg(format!("/Fe{}", c_bin.display()))
                .output()
            {
                let _ = std::fs::remove_file(&c_path);
                let _ = std::fs::remove_file(&obj_path);
                assert!(
                    c_out.status.success(),
                    "cl parity compile failed for '{}' / '{}':\n{}\n{}",
                    chart.name,
                    scenario.name,
                    String::from_utf8_lossy(&c_out.stdout),
                    String::from_utf8_lossy(&c_out.stderr)
                );
                c_compiled = true;
            }
        }
        let _ = std::fs::remove_file(&c_path);
        if c_compiled {
            let c_run = Command::new(&c_bin).output().expect("exec c binary");
            let _ = std::fs::remove_file(&c_bin);
            if cfg!(target_os = "windows") {
                let _ = std::fs::remove_file(c_bin.with_extension("pdb"));
            }
            assert!(c_run.status.success(), "c binary failed for '{}'", chart.name);
            let c_stdout = String::from_utf8_lossy(&c_run.stdout);
            let c_lines: Vec<String> = c_stdout.lines().map(String::from).collect();
            assert_eq!(
                c_lines, expected_lines,
                "C99 parity mismatch for '{}' / '{}'",
                chart.name, scenario.name
            );
        }
    }

    #[test]
    fn test_codegen_sim_parity_rust_and_c99() {
        use crate::model::{ChartFunction, ChartMessage, EnumDef, StructDef, TestScenario};

        // 1. All presets and their TestScenarios
        for preset in all_presets() {
            assert!(
                !preset.scenarios.is_empty(),
                "Preset '{}' should have scenarios",
                preset.name
            );
            for scenario in &preset.scenarios {
                run_parity_for_chart(&preset, scenario);
            }
        }

        // 2. Synthetic chart testing ChartFunction, ChartMessage, EnumDef, StructDef, and fixed-size arrays
        let mut chart = Chart::blank();
        chart.name = "ParityFeatureTest".into();
        chart.enums.push(EnumDef {
            name: "Mode".into(),
            variants: vec![("Idle".into(), 0), ("Run".into(), 2), ("Fault".into(), 5)],
        });
        chart.structs.push(StructDef {
            name: "Packet".into(),
            fields: vec![
                ("id".into(), DataType::Int),
                ("gain".into(), DataType::Float),
                ("ok".into(), DataType::Bool),
            ],
        });
        chart.messages.push(ChartMessage {
            name: "cmd".into(),
            data_type: DataType::Int,
            queue_capacity: 4,
        });
        let f1_id = chart.alloc_id();
        chart.functions.push(ChartFunction {
            id: f1_id,
            name: "compute".into(),
            params: vec![("x".into(), DataType::Float), ("k".into(), DataType::Int)],
            return_type: DataType::Float,
            body: "return x * k + 1.0;".into(),
        });
        let f2_id = chart.alloc_id();
        chart.functions.push(ChartFunction {
            id: f2_id,
            name: "bump".into(),
            params: vec![("n".into(), DataType::Int)],
            return_type: DataType::Int,
            body: "result = n + 10; return;".into(),
        });

        for (name, dt, init, array_len, struct_type) in [
            ("pkt", DataType::Int, Value::Int(0), None, Some("Packet".to_string())),
            ("arr", DataType::Int, Value::Int(1), Some(4), None),
            ("out_val", DataType::Float, Value::Float(0.0), None, None),
            ("msg_val", DataType::Int, Value::Int(0), None, None),
            ("msg_len", DataType::Int, Value::Int(0), None, None),
            ("mode_code", DataType::Int, Value::Int(0), None, None),
        ] {
            chart.symbols.push(Symbol {
                name: name.into(),
                scope: SymbolScope::Local,
                data_type: dt,
                initial_value: init,
                min: None,
                max: None,
                array_len,
                struct_type,
            });
        }

        let s_init = chart.alloc_id();
        let s_active = chart.alloc_id();
        let s_done = chart.alloc_id();
        chart.states.push(StateNode {
            id: s_init,
            name: "Init".into(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: pkt.id = 7; pkt.gain = 2.5; pkt.ok = true; arr[1] = 5; arr[2] += 3; mode_code = Mode.Run; send(cmd, 42); send(cmd, 99); msg_len = length(cmd);".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s_active,
            name: "Active".into(),
            parent: None,
            rect: Rect::new(180.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s_done,
            name: "Done".into(),
            parent: None,
            rect: Rect::new(360.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });

        let t0 = chart.alloc_id();
        chart.transitions.push(Transition {
            id: t0,
            source: None,
            target: Endpoint::State(s_init),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let t1 = chart.alloc_id();
        chart.transitions.push(Transition {
            id: t1,
            source: Some(Endpoint::State(s_init)),
            target: Endpoint::State(s_active),
            label: "[mode_code == Mode.Run] / { out_val = compute(pkt.gain, arr[1]); arr[0] = bump(arr[2]); msg_val = receive(cmd); msg_len = length(cmd); }".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let t2 = chart.alloc_id();
        chart.transitions.push(Transition {
            id: t2,
            source: Some(Endpoint::State(s_active)),
            target: Endpoint::State(s_done),
            label: "[has_msg(cmd)] / { msg_val = peek(cmd); arr[3] = receive(cmd); msg_len = length(cmd); }".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });

        let sc_id = chart.alloc_id();
        let sc = TestScenario {
            id: sc_id,
            name: "FeatureParity".into(),
            duration_ticks: 3,
            steps: Vec::new(),
            assertions: Vec::new(),
        };
        run_parity_for_chart(&chart, &sc);

        // 3. Parity test for send_msg(), init-time entry: send(...), Float->Int rounding,
        //    ChartFunction param collisions + temporal inside ChartFunction, and Enum/Struct name collisions.
        let mut chart3 = Chart::blank();
        chart3.name = "AuditParityTest".into();
        chart3.events.push(crate::model::ChartEvent {
            name: "GO".into(),
            description: String::new(),
        });
        chart3.enums.push(EnumDef {
            name: "State".into(),
            variants: vec![("Zero".into(), 0), ("One".into(), 1)],
        });
        chart3.structs.push(StructDef {
            name: "Event".into(),
            fields: vec![("code".into(), DataType::Int)],
        });
        chart3.messages.push(ChartMessage {
            name: "cmd".into(),
            data_type: DataType::Int,
            queue_capacity: 4,
        });
        let f_col_id = chart3.alloc_id();
        chart3.functions.push(ChartFunction {
            id: f_col_id,
            name: "collide_fn".into(),
            params: vec![
                ("self".into(), DataType::Int),
                ("result".into(), DataType::Int),
                ("x".into(), DataType::Int),
            ],
            return_type: DataType::Int,
            body: "return self + result + after(x, tick);".into(),
        });
        for (name, dt, init, struct_type) in [
            ("ev_box", DataType::Int, Value::Int(0), Some("Event".to_string())),
            ("v1", DataType::Int, Value::Int(0), None),
            ("v2", DataType::Int, Value::Int(0), None),
            ("fn_out", DataType::Int, Value::Int(0), None),
            ("init_ok", DataType::Int, Value::Int(0), None),
        ] {
            chart3.symbols.push(Symbol {
                name: name.into(),
                scope: SymbolScope::Local,
                data_type: dt,
                initial_value: init,
                min: None,
                max: None,
                array_len: None,
                struct_type,
            });
        }
        let s3_start = chart3.alloc_id();
        let s3_ready = chart3.alloc_id();
        let s3_end = chart3.alloc_id();
        chart3.states.push(StateNode {
            id: s3_start,
            name: "Start".into(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: send(GO);".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart3.states.push(StateNode {
            id: s3_ready,
            name: "Ready".into(),
            parent: None,
            rect: Rect::new(150.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: init_ok = 1; ev_box.code = State.One; send_msg(cmd, 1.6); v1 = receive(cmd); fn_out = collide_fn(2, 3, 1);".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart3.states.push(StateNode {
            id: s3_end,
            name: "End".into(),
            parent: None,
            rect: Rect::new(300.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: v2 = receive(cmd);".into(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let t3_0 = chart3.alloc_id();
        chart3.transitions.push(Transition {
            id: t3_0,
            source: None,
            target: Endpoint::State(s3_start),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let t3_1 = chart3.alloc_id();
        chart3.transitions.push(Transition {
            id: t3_1,
            source: Some(Endpoint::State(s3_start)),
            target: Endpoint::State(s3_ready),
            label: "GO".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let t3_2 = chart3.alloc_id();
        chart3.transitions.push(Transition {
            id: t3_2,
            source: Some(Endpoint::State(s3_ready)),
            target: Endpoint::State(s3_end),
            label: "[send_msg(cmd, 2.6)]".into(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let sc3_id = chart3.alloc_id();
        let sc3 = TestScenario {
            id: sc3_id,
            name: "AuditParity".into(),
            duration_ticks: 2,
            steps: Vec::new(),
            assertions: Vec::new(),
        };
        run_parity_for_chart(&chart3, &sc3);
    }
}

fn emit_rust_exit_descendants(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    parent: Option<StateId>,
) {
    let fn_suffix = parent.map(|id| id.to_string()).unwrap_or_else(|| "root".into());
    let _ = writeln!(out, "    fn exit_descendants_{}(&mut self) {{", fn_suffix);
    let mut children = chart.children_of(parent);
    children.reverse();
    for cid in children {
        let c_idx = meta.idx(cid);
        let _ = writeln!(out, "        if self.active[{}] {{", c_idx);
        if let Some(pid) = parent {
            let p_idx = meta.idx(pid);
            if chart
                .state(pid)
                .is_some_and(|s| s.decomposition == Decomposition::Exclusive)
            {
                let _ = writeln!(out, "            self.history[{}] = {};", p_idx, c_idx);
            }
            if chart.history_junction_in(pid) == Some(JunctionKind::DeepHistory) {
                for st in &chart.states {
                    let s_idx = meta.idx(st.id);
                    if st.id != pid && chart.is_ancestor(pid, st.id) {
                        let _ = writeln!(
                            out,
                            "            self.deep_history_{}[{}] = self.active[{}];",
                            pid, s_idx, s_idx
                        );
                    } else {
                        let _ = writeln!(
                            out,
                            "            self.deep_history_{}[{}] = false;",
                            pid, s_idx
                        );
                    }
                }
            }
        }
        if !chart.children_of(Some(cid)).is_empty() {
            let _ = writeln!(out, "            self.exit_descendants_{}();", cid);
        }
        let _ = writeln!(out, "            self.exit_single_{}();", cid);
        let _ = writeln!(out, "        }}");
    }
    let _ = writeln!(out, "    }}\n");
}

fn emit_rust_enter_container(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    parent: Option<StateId>,
) {
    let fn_suffix = parent.map(|id| id.to_string()).unwrap_or_else(|| "root".into());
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

    let _ = writeln!(
        out,
        "    fn enter_container_{}(&mut self, allow_history: bool) {{",
        fn_suffix
    );
    if decomp == Decomposition::Parallel {
        for cid in &children {
            let _ = writeln!(out, "        self.enter_single_{}();", cid);
            if !chart.children_of(Some(*cid)).is_empty() {
                let _ = writeln!(
                    out,
                    "        self.enter_container_{}(allow_history);",
                    cid
                );
            }
        }
        let _ = writeln!(out, "    }}\n");
        return;
    }

    if let Some(pid) = parent {
        let p_idx = meta.idx(pid);
        match chart.history_junction_in(pid) {
            Some(JunctionKind::DeepHistory) => {
                let _ = writeln!(out, "        if allow_history && self.deep_history_{}.iter().any(|&b| b) {{", pid);
                for st in chart.states_sorted_by_depth() {
                    if st.id != pid && chart.is_ancestor(pid, st.id) {
                        let s_idx = meta.idx(st.id);
                        let _ = writeln!(
                            out,
                            "            if self.deep_history_{}[{}] {{ self.enter_single_{}(); }}",
                            pid, s_idx, st.id
                        );
                    }
                }
                let _ = writeln!(out, "            return;");
                let _ = writeln!(out, "        }}");
            }
            Some(JunctionKind::History) => {
                let _ = writeln!(out, "        if allow_history && self.history[{}] >= 0 {{", p_idx);
                let _ = writeln!(out, "            match self.history[{}] {{", p_idx);
                for cid in &children {
                    let c_idx = meta.idx(*cid);
                    let _ = writeln!(out, "                {} => {{", c_idx);
                    let _ = writeln!(out, "                    self.enter_single_{}();", cid);
                    if !chart.children_of(Some(*cid)).is_empty() {
                        let _ = writeln!(out, "                    self.enter_container_{}(true);", cid);
                    }
                    let _ = writeln!(out, "                    return;");
                    let _ = writeln!(out, "                }}");
                }
                let _ = writeln!(out, "                _ => {{}}");
                let _ = writeln!(out, "            }}");
                let _ = writeln!(out, "        }}");
            }
            _ => {}
        }
    }

    let ctx_idx = parent.map(|p| meta.idx(p)).or_else(|| Some(meta.idx(children[0])));
    let defaults: Vec<TransitionId> = chart
        .default_transitions_for(parent)
        .into_iter()
        .map(|t| t.id)
        .collect();
    for tid in defaults {
        let mut visited = HashSet::new();
        let mut cond_acts = Vec::new();
        let mut trans_acts = Vec::new();
        emit_rust_default_transition(
            out,
            chart,
            meta,
            tid,
            ctx_idx,
            "        ",
            &mut visited,
            &mut cond_acts,
            &mut trans_acts,
        );
    }

    let first = children[0];
    let _ = writeln!(out, "        self.enter_single_{}();", first);
    if !chart.children_of(Some(first)).is_empty() {
        let _ = writeln!(out, "        self.enter_container_{}(false);", first);
    }
    let _ = writeln!(out, "    }}\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_rust_default_transition(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    tid: TransitionId,
    ctx_idx: Option<usize>,
    indent: &str,
    visited: &mut HashSet<JunctionId>,
    cond_acts: &mut Vec<Vec<Stmt>>,
    trans_acts: &mut Vec<Vec<Stmt>>,
) {
    let Some(tr) = chart.transition(tid) else {
        return;
    };
    let Ok(parsed) = parse_transition_label(&tr.label) else {
        return;
    };
    let cond_str = parsed
        .condition
        .as_ref()
        .map(|c| {
            let t = infer_rust_type(c, chart);
            let s = fmt_expr_rust(c, chart, meta, ctx_idx, false);
            cast_rust_expr(s, t, DataType::Bool)
        })
        .unwrap_or_else(|| "true".to_string());

    let _ = writeln!(out, "{}if {} {{", indent, cond_str);
    let inner_indent = format!("{}    ", indent);
    cond_acts.push(parsed.condition_action.clone());
    trans_acts.push(parsed.transition_action.clone());

    match tr.target {
        Endpoint::State(target_id) => {
            for ca in cond_acts.iter() {
                if !ca.is_empty() {
                    out.push_str(&fmt_stmts_rust(ca, chart, meta, ctx_idx, false, &inner_indent));
                }
            }
            for ta in trans_acts.iter() {
                if !ta.is_empty() {
                    out.push_str(&fmt_stmts_rust(ta, chart, meta, ctx_idx, false, &inner_indent));
                }
            }
            let _ = writeln!(out, "{}self.enter_single_{}();", inner_indent, target_id);
            if !chart.children_of(Some(target_id)).is_empty() {
                let _ = writeln!(
                    out,
                    "{}self.enter_container_{}(false);",
                    inner_indent, target_id
                );
            }
            let _ = writeln!(out, "{}return;", inner_indent);
        }
        Endpoint::Junction(jid) => {
            if let Some(j) = chart.junction(jid) {
                if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory) {
                    if let Some(target_id) = j.parent {
                        for ca in cond_acts.iter() {
                            if !ca.is_empty() {
                                out.push_str(&fmt_stmts_rust(
                                    ca,
                                    chart,
                                    meta,
                                    ctx_idx,
                                    false,
                                    &inner_indent,
                                ));
                            }
                        }
                        for ta in trans_acts.iter() {
                            if !ta.is_empty() {
                                out.push_str(&fmt_stmts_rust(
                                    ta,
                                    chart,
                                    meta,
                                    ctx_idx,
                                    false,
                                    &inner_indent,
                                ));
                            }
                        }
                        let _ = writeln!(out, "{}self.enter_single_{}();", inner_indent, target_id);
                        if !chart.children_of(Some(target_id)).is_empty() {
                            let _ = writeln!(
                                out,
                                "{}self.enter_container_{}(true);",
                                inner_indent, target_id
                            );
                        }
                        let _ = writeln!(out, "{}return;", inner_indent);
                    }
                    cond_acts.pop();
                    trans_acts.pop();
                    let _ = writeln!(out, "{}}}", indent);
                    return;
                }
            }
            if visited.insert(jid) {
                let outgoing: Vec<TransitionId> = chart
                    .outgoing_transitions(Endpoint::Junction(jid))
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                for next_tid in outgoing {
                    emit_rust_default_transition(
                        out,
                        chart,
                        meta,
                        next_tid,
                        ctx_idx,
                        &inner_indent,
                        visited,
                        cond_acts,
                        trans_acts,
                    );
                }
                visited.remove(&jid);
            }
        }
    }

    cond_acts.pop();
    trans_acts.pop();
    let _ = writeln!(out, "{}}}", indent);
}

fn emit_rust_step_state(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    st: &crate::model::StateNode,
) {
    let cname = &meta.cname;
    let idx = meta.idx(st.id);
    let _ = writeln!(
        out,
        "    fn step_state_{}(&mut self, event: Option<{}Event>) {{",
        st.id, cname
    );
    let _ = writeln!(out, "        if !self.active[{}] {{ return; }}", idx);
    if !chart.events.is_empty() {
        let _ = writeln!(out, "        if let Some(ev) = event {{");
        let _ = writeln!(out, "            let ei = match ev {{");
        for (ei, ev) in chart.events.iter().enumerate() {
            let _ = writeln!(
                out,
                "                {}Event::{} => {},",
                cname,
                sanitize_ident(&ev.name),
                ei
            );
        }
        let _ = writeln!(out, "            }};");
        let _ = writeln!(out, "            self.event_counts[{}][ei] += 1;", idx);
        let _ = writeln!(out, "        }}");
    }

    let all_outgoing = chart.outgoing_transitions(Endpoint::State(st.id));
    let outer_outgoing: Vec<TransitionId> = all_outgoing
        .iter()
        .filter(|t| !t.is_inner)
        .map(|t| t.id)
        .collect();
    let inner_outgoing: Vec<TransitionId> = all_outgoing
        .iter()
        .filter(|t| t.is_inner)
        .map(|t| t.id)
        .collect();

    let mut emitted_any = false;
    let mut prev_was_junction = false;
    for tid in outer_outgoing {
        let mut visited = HashSet::new();
        let mut trans_acts = Vec::new();
        let emitted = emit_rust_transition_branch(
            out,
            chart,
            meta,
            st.id,
            idx,
            tid,
            false,
            "        ",
            emitted_any && !prev_was_junction,
            &mut visited,
            &mut trans_acts,
        );
        if emitted {
            emitted_any = true;
            prev_was_junction = chart
                .transition(tid)
                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
        }
    }

    if let Some(parsed) = meta.state_actions.get(&st.id) {
        if !parsed.during.is_empty() {
            out.push_str(&fmt_stmts_rust(&parsed.during, chart, meta, Some(idx), true, "        "));
        }
        for (ev_name, stmts) in &parsed.on_event {
            if !stmts.is_empty() && chart.events.iter().any(|e| e.name == *ev_name) {
                let _ = writeln!(
                    out,
                    "        if event == Some({}Event::{}) {{",
                    cname,
                    sanitize_ident(ev_name)
                );
                out.push_str(&fmt_stmts_rust(stmts, chart, meta, Some(idx), true, "            "));
                let _ = writeln!(out, "        }}");
            }
        }
        for (pred, stmts) in &parsed.on_temporal {
            if !stmts.is_empty() {
                let t = infer_rust_type(pred, chart);
                let s = fmt_expr_rust(pred, chart, meta, Some(idx), true);
                let pred_s = cast_rust_expr(s, t, DataType::Bool);
                let _ = writeln!(out, "        if {} {{", pred_s);
                out.push_str(&fmt_stmts_rust(stmts, chart, meta, Some(idx), true, "            "));
                let _ = writeln!(out, "        }}");
            }
        }
    }

    let mut inner_emitted_any = false;
    let mut inner_prev_was_junction = false;
    for tid in inner_outgoing {
        let mut visited = HashSet::new();
        let mut trans_acts = Vec::new();
        let emitted = emit_rust_transition_branch(
            out,
            chart,
            meta,
            st.id,
            idx,
            tid,
            true,
            "        ",
            inner_emitted_any && !inner_prev_was_junction,
            &mut visited,
            &mut trans_acts,
        );
        if emitted {
            inner_emitted_any = true;
            inner_prev_was_junction = chart
                .transition(tid)
                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
        }
    }

    let children = chart.children_of(Some(st.id));
    if !children.is_empty() {
        if st.decomposition == Decomposition::Parallel {
            for cid in children {
                let c_idx = meta.idx(cid);
                let _ = writeln!(
                    out,
                    "        if self.active[{}] {{ self.step_state_{}(event); }}",
                    c_idx, cid
                );
            }
        } else {
            for (i, cid) in children.iter().enumerate() {
                let c_idx = meta.idx(*cid);
                let kw = if i == 0 { "if" } else { "else if" };
                let _ = writeln!(
                    out,
                    "        {} self.active[{}] {{ self.step_state_{}(event); }}",
                    kw, c_idx, cid
                );
            }
        }
    }

    let _ = writeln!(out, "    }}\n");
}

#[allow(clippy::too_many_arguments)]
fn emit_rust_transition_branch(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    src_state: StateId,
    ctx_idx: usize,
    tid: TransitionId,
    is_inner: bool,
    indent: &str,
    use_else_if: bool,
    visited: &mut HashSet<JunctionId>,
    trans_acts: &mut Vec<Vec<Stmt>>,
) -> bool {
    let Some(tr) = chart.transition(tid) else {
        return false;
    };
    let Ok(parsed) = parse_transition_label(&tr.label) else {
        return false;
    };
    let mut checks = Vec::new();
    if let Some(ref ev) = parsed.event {
        if chart.events.iter().any(|e| e.name == *ev) {
            checks.push(format!(
                "event == Some({}Event::{})",
                meta.cname,
                sanitize_ident(ev)
            ));
        } else {
            checks.push("false".to_string());
        }
    }
    if let Some(ref cond) = parsed.condition {
        let t = infer_rust_type(cond, chart);
        let s = fmt_expr_rust(cond, chart, meta, Some(ctx_idx), true);
        checks.push(cast_rust_expr(s, t, DataType::Bool));
    }
    let cond_str = if checks.is_empty() {
        "true".to_string()
    } else {
        checks.join(" && ")
    };

    let kw = if use_else_if { "else if" } else { "if" };
    let _ = writeln!(out, "{}{} {} {{", indent, kw, cond_str);
    let inner_indent = format!("{}    ", indent);

    if !parsed.condition_action.is_empty() {
        out.push_str(&fmt_stmts_rust(
            &parsed.condition_action,
            chart,
            meta,
            Some(ctx_idx),
            true,
            &inner_indent,
        ));
    }
    trans_acts.push(parsed.transition_action.clone());

    match tr.target {
        Endpoint::State(dst_id) => {
            emit_rust_fire_to_state(
                out,
                chart,
                meta,
                src_state,
                dst_id,
                ctx_idx,
                is_inner && chart.is_ancestor(src_state, dst_id),
                trans_acts,
                &inner_indent,
            );
            let _ = writeln!(out, "{}return;", inner_indent);
        }
        Endpoint::Junction(jid) => {
            if let Some(j) = chart.junction(jid) {
                if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory) {
                    if let Some(dst_id) = j.parent {
                        emit_rust_fire_to_state(
                            out,
                            chart,
                            meta,
                            src_state,
                            dst_id,
                            ctx_idx,
                            is_inner && chart.is_ancestor(src_state, dst_id),
                            trans_acts,
                            &inner_indent,
                        );
                        let _ = writeln!(out, "{}return;", inner_indent);
                    }
                    trans_acts.pop();
                    let _ = writeln!(out, "{}}}", indent);
                    return true;
                }
            }
            if visited.insert(jid) {
                let outgoing: Vec<TransitionId> = chart
                    .outgoing_transitions(Endpoint::Junction(jid))
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                if outgoing.is_empty() {
                    // Terminating connective junction: condition actions already ran; transition actions are skipped.
                    let _ = writeln!(out, "{}return;", inner_indent);
                } else {
                    let mut sub_emitted = false;
                    let mut prev_j = false;
                    for next_tid in outgoing {
                        let ok = emit_rust_transition_branch(
                            out,
                            chart,
                            meta,
                            src_state,
                            ctx_idx,
                            next_tid,
                            is_inner,
                            &inner_indent,
                            sub_emitted && !prev_j,
                            visited,
                            trans_acts,
                        );
                        if ok {
                            sub_emitted = true;
                            prev_j = chart
                                .transition(next_tid)
                                .is_some_and(|t| matches!(t.target, Endpoint::Junction(_)));
                        }
                    }
                }
                visited.remove(&jid);
            }
        }
    }

    trans_acts.pop();
    let _ = writeln!(out, "{}}}", indent);
    true
}

#[allow(clippy::too_many_arguments)]
fn emit_rust_fire_to_state(
    out: &mut String,
    chart: &Chart,
    meta: &CodegenMeta,
    src_state: StateId,
    dst_state: StateId,
    ctx_idx: usize,
    is_inner: bool,
    trans_acts: &[Vec<Stmt>],
    indent: &str,
) {
    let effective_inner = is_inner && chart.is_ancestor(src_state, dst_state);
    if effective_inner {
        if !chart.children_of(Some(src_state)).is_empty() {
            let _ = writeln!(out, "{}self.exit_descendants_{}();", indent, src_state);
        }
        for ta in trans_acts {
            if !ta.is_empty() {
                out.push_str(&fmt_stmts_rust(ta, chart, meta, Some(ctx_idx), true, indent));
            }
        }
        let dst_ancestors = chart.ancestors_of(dst_state);
        let start_idx = dst_ancestors
            .iter()
            .position(|&id| id == src_state)
            .map(|i| i + 1)
            .unwrap_or(0);
        for i in start_idx..dst_ancestors.len() {
            let sid = dst_ancestors[i];
            let _ = writeln!(out, "{}self.enter_single_{}();", indent, sid);
            if chart
                .state(sid)
                .is_some_and(|s| s.decomposition == Decomposition::Parallel)
            {
                let next_in_path = dst_ancestors.get(i + 1).copied();
                for child_id in chart.children_of(Some(sid)) {
                    if next_in_path != Some(child_id) {
                        let _ = writeln!(out, "{}self.enter_single_{}();", indent, child_id);
                        if !chart.children_of(Some(child_id)).is_empty() {
                            let _ = writeln!(
                                out,
                                "{}self.enter_container_{}(true);",
                                indent, child_id
                            );
                        }
                    }
                }
            }
        }
        if !chart.children_of(Some(dst_state)).is_empty() {
            let _ = writeln!(out, "{}self.enter_container_{}(true);", indent, dst_state);
        }
        return;
    }

    let lca = chart.lca(src_state, dst_state);
    match lca {
        Some(lca_id) => {
            if !chart.children_of(Some(lca_id)).is_empty() {
                let _ = writeln!(out, "{}self.exit_descendants_{}();", indent, lca_id);
            }
        }
        None => {
            let _ = writeln!(out, "{}self.exit_descendants_root();", indent);
        }
    }

    for ta in trans_acts {
        if !ta.is_empty() {
            out.push_str(&fmt_stmts_rust(ta, chart, meta, Some(ctx_idx), true, indent));
        }
    }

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
        let _ = writeln!(out, "{}self.enter_single_{}();", indent, sid);
        if chart
            .state(sid)
            .is_some_and(|s| s.decomposition == Decomposition::Parallel)
        {
            let next_in_path = dst_ancestors.get(i + 1).copied();
            for child_id in chart.children_of(Some(sid)) {
                if next_in_path != Some(child_id) {
                    let _ = writeln!(out, "{}self.enter_single_{}();", indent, child_id);
                    if !chart.children_of(Some(child_id)).is_empty() {
                        let _ = writeln!(
                            out,
                            "{}self.enter_container_{}(true);",
                            indent, child_id
                        );
                    }
                }
            }
        }
    }
    if !chart.children_of(Some(dst_state)).is_empty() {
        let _ = writeln!(out, "{}self.enter_container_{}(true);", indent, dst_state);
    }
}
