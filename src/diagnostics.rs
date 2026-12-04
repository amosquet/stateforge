use std::collections::{HashMap, HashSet};

use crate::lang::{
    Expr, Stmt, collect_expr_idents, collect_stmt_idents, parse_expr, parse_state_actions,
    parse_stmts, parse_transition_label,
};
use crate::model::{
    Chart, Decomposition, Endpoint, JunctionId, JunctionKind, StateId, TransitionId, TruthTableId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagTarget {
    Chart,
    State(StateId),
    Transition(TransitionId),
    Junction(JunctionId),
    TruthTable(TruthTableId),
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub target: DiagTarget,
}

struct KnownContext {
    symbols: HashSet<String>,
    events: HashSet<String>,
    tts: HashSet<String>,
    funcs: HashSet<String>,
    messages: HashSet<String>,
    enums: HashSet<String>,
    states: HashSet<String>,
}

fn check_expr_calls(
    expr: &Expr,
    known: &KnownContext,
    target: DiagTarget,
    diags: &mut Vec<Diagnostic>,
) {
    match expr {
        Expr::Unary { expr, .. } => check_expr_calls(expr, known, target, diags),
        Expr::Binary { lhs, rhs, .. } => {
            check_expr_calls(lhs, known, target, diags);
            check_expr_calls(rhs, known, target, diags);
        }
        Expr::Index(base, idx) => {
            check_expr_calls(base, known, target, diags);
            check_expr_calls(idx, known, target, diags);
        }
        Expr::Field(base, _) => {
            check_expr_calls(base, known, target, diags);
        }
        Expr::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            if matches!(lower.as_str(), "in" | "enter" | "exit") {
                if let Some(Expr::Ident(state_name)) = args.first() {
                    if !known.states.contains(state_name) {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!(
                                "{}({}) references unknown state '{}'",
                                name, state_name, state_name
                            ),
                            target,
                        });
                    }
                }
            } else if matches!(lower.as_str(), "after" | "before" | "at" | "every") {
                if let Some(Expr::Ident(unit)) = args.get(1) {
                    let u_lower = unit.to_ascii_lowercase();
                    if !matches!(u_lower.as_str(), "tick" | "ticks" | "sec" | "s" | "secs")
                        && !known.events.contains(unit)
                    {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!(
                                "{}() temporal unit '{}' is not 'tick', 'sec', or a declared event",
                                name, unit
                            ),
                            target,
                        });
                    }
                }
            } else if matches!(
                lower.as_str(),
                "receive" | "peek" | "discard" | "length" | "isvalid" | "has_msg" | "send_msg"
            ) {
                if let Some(Expr::Ident(msg_name)) = args.first() {
                    if !known.messages.contains(msg_name) {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!("{}({}) references undeclared message '{}'", name, msg_name, msg_name),
                            target,
                        });
                    }
                }
            } else if lower == "send" {
                if let Some(Expr::Ident(ev_or_msg)) = args.first() {
                    if !known.events.contains(ev_or_msg) && !known.messages.contains(ev_or_msg) {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!("send({}) references undeclared event or message '{}'", ev_or_msg, ev_or_msg),
                            target,
                        });
                    }
                }
            } else if !known.tts.contains(name)
                && !known.funcs.contains(name)
                && !matches!(
                    lower.as_str(),
                    "elapsed"
                        | "abs"
                        | "min"
                        | "max"
                        | "clamp"
                        | "sin"
                        | "cos"
                        | "sqrt"
                        | "floor"
                        | "ceil"
                        | "haschanged"
                        | "chg"
                )
            {
                diags.push(Diagnostic {
                    severity: Severity::Warning,
                    message: format!("Call to unknown function or truth table '{}'", name),
                    target,
                });
            }
            for a in args {
                check_expr_calls(a, known, target, diags);
            }
        }
        Expr::Number(_) | Expr::Int(_) | Expr::Bool(_) | Expr::Ident(_) => {}
    }
}

fn check_stmt_symbols(
    stmts: &[Stmt],
    known: &KnownContext,
    extra_locals: Option<&HashSet<String>>,
    target: DiagTarget,
    diags: &mut Vec<Diagnostic>,
) {
    let mut idents = HashSet::new();
    for s in stmts {
        match s {
            Stmt::Assign { target: lhs, expr, .. } => {
                if !known.symbols.contains(lhs)
                    && !extra_locals.is_some_and(|l| l.contains(lhs))
                {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!("Assignment to undeclared symbol '{}'", lhs),
                        target,
                    });
                }
                check_expr_calls(expr, known, target, diags);
                collect_expr_idents(expr, &mut idents);
            }
            Stmt::IndexAssign { name, index, value, .. } => {
                if !known.symbols.contains(name)
                    && !extra_locals.is_some_and(|l| l.contains(name))
                {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!("Indexed assignment to undeclared symbol '{}'", name),
                        target,
                    });
                }
                check_expr_calls(index, known, target, diags);
                check_expr_calls(value, known, target, diags);
                collect_expr_idents(index, &mut idents);
                collect_expr_idents(value, &mut idents);
            }
            Stmt::FieldAssign { target: lhs, value, .. } => {
                if !known.symbols.contains(lhs)
                    && !extra_locals.is_some_and(|l| l.contains(lhs))
                {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!("Field assignment to undeclared symbol '{}'", lhs),
                        target,
                    });
                }
                check_expr_calls(value, known, target, diags);
                collect_expr_idents(value, &mut idents);
            }
            Stmt::Inc(lhs) | Stmt::Dec(lhs) => {
                if !known.symbols.contains(lhs)
                    && !extra_locals.is_some_and(|l| l.contains(lhs))
                {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!("Increment/decrement of undeclared symbol '{}'", lhs),
                        target,
                    });
                }
            }
            Stmt::Return(opt_expr) => {
                if extra_locals.is_none() {
                    diags.push(Diagnostic {
                        severity: Severity::Error,
                        message: "'return' statement is only valid inside a ChartFunction"
                            .to_string(),
                        target,
                    });
                }
                if let Some(expr) = opt_expr {
                    check_expr_calls(expr, known, target, diags);
                    collect_expr_idents(expr, &mut idents);
                }
            }
            Stmt::Call { name, args } => {
                let lower = name.to_ascii_lowercase();
                if lower == "send" {
                    if let Some(Expr::Ident(ev)) = args.first() {
                        let is_msg = known.messages.contains(ev);
                        if !known.events.contains(ev) && !is_msg {
                            diags.push(Diagnostic {
                                severity: Severity::Warning,
                                message: format!("send({}) references undeclared event or message '{}'", ev, ev),
                                target,
                            });
                        }
                        if is_msg {
                            if args.len() != 2 {
                                diags.push(Diagnostic {
                                    severity: Severity::Warning,
                                    message: format!("send({}, val) for message '{}' requires 2 arguments", ev, ev),
                                    target,
                                });
                            }
                            if let Some(val_expr) = args.get(1) {
                                check_expr_calls(val_expr, known, target, diags);
                                collect_expr_idents(val_expr, &mut idents);
                            }
                        } else {
                            if let Some(arg2) = args.get(1) {
                                if let Expr::Ident(target_state) = arg2 {
                                    if !known.states.contains(target_state) {
                                        diags.push(Diagnostic {
                                            severity: Severity::Warning,
                                            message: format!(
                                                "send({}, {}) references unknown target state '{}'",
                                                ev, target_state, target_state
                                            ),
                                            target,
                                        });
                                    }
                                } else {
                                    diags.push(Diagnostic {
                                        severity: Severity::Warning,
                                        message: "send() second argument must be a target state identifier".to_string(),
                                        target,
                                    });
                                }
                            }
                            if args.len() > 2 {
                                diags.push(Diagnostic {
                                    severity: Severity::Warning,
                                    message: "send() accepts at most 2 arguments".to_string(),
                                    target,
                                });
                            }
                        }
                    } else {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: "send() requires an event or message identifier".to_string(),
                            target,
                        });
                    }
                } else {
                    if matches!(
                        lower.as_str(),
                        "receive" | "peek" | "discard" | "length" | "isvalid" | "has_msg" | "send_msg"
                    ) {
                        if let Some(Expr::Ident(msg_name)) = args.first() {
                            if !known.messages.contains(msg_name) {
                                diags.push(Diagnostic {
                                    severity: Severity::Warning,
                                    message: format!("{}({}) references undeclared message '{}'", name, msg_name, msg_name),
                                    target,
                                });
                            }
                        }
                    } else if !known.tts.contains(name)
                        && !known.funcs.contains(name)
                        && !matches!(
                            lower.as_str(),
                            "abs" | "min" | "max" | "clamp" | "sin" | "cos" | "sqrt" | "floor" | "ceil"
                        )
                    {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!("Call to unknown function or truth table '{}'", name),
                            target,
                        });
                    }
                    collect_stmt_idents(s, &mut idents);
                    for a in args {
                        check_expr_calls(a, known, target, diags);
                    }
                }
            }
        }
    }
    for id in idents {
        if !known.symbols.contains(&id)
            && !known.enums.contains(&id)
            && !extra_locals.is_some_and(|l| l.contains(&id))
        {
            diags.push(Diagnostic {
                severity: Severity::Warning,
                message: format!("Expression references undeclared symbol '{}'", id),
                target,
            });
        }
    }
}

pub fn analyze_chart(chart: &Chart) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let known = KnownContext {
        symbols: chart.symbols.iter().map(|s| s.name.clone()).collect(),
        events: chart.events.iter().map(|e| e.name.clone()).collect(),
        tts: chart.truth_tables.iter().map(|t| t.name.clone()).collect(),
        funcs: chart.functions.iter().map(|f| f.name.clone()).collect(),
        messages: chart.messages.iter().map(|m| m.name.clone()).collect(),
        enums: chart.enums.iter().map(|e| e.name.clone()).collect(),
        states: chart.states.iter().map(|s| s.name.clone()).collect(),
    };
    let known_structs: HashSet<String> = chart.structs.iter().map(|s| s.name.clone()).collect();

    // 1. Root default transition check for Exclusive root
    let root_children = chart.children_of(None);
    if chart.decomposition == Decomposition::Exclusive
        && !root_children.is_empty()
        && chart.default_transitions_for(None).is_empty()
    {
        diags.push(Diagnostic {
            severity: Severity::Warning,
            message: "Chart has no default transition; simulator will fall back to first state"
                .to_string(),
            target: DiagTarget::Chart,
        });
    }

    // 2. Duplicate state names & state action syntax
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for st in &chart.states {
        *name_counts.entry(st.name.as_str()).or_insert(0) += 1;
    }

    for st in &chart.states {
        if name_counts.get(st.name.as_str()).copied().unwrap_or(0) > 1 {
            diags.push(Diagnostic {
                severity: Severity::Warning,
                message: format!("Duplicate state name '{}'", st.name),
                target: DiagTarget::State(st.id),
            });
        }

        let children = chart.children_of(Some(st.id));
        if st.decomposition == Decomposition::Exclusive
            && !children.is_empty()
            && chart.default_transitions_for(Some(st.id)).is_empty()
        {
            diags.push(Diagnostic {
                severity: Severity::Warning,
                message: format!(
                    "Exclusive superstate '{}' has substates but no default transition",
                    st.name
                ),
                target: DiagTarget::State(st.id),
            });
        }

        match parse_state_actions(&st.actions_text) {
            Ok(parsed) => {
                let t = DiagTarget::State(st.id);
                check_stmt_symbols(&parsed.entry, &known, None, t, &mut diags);
                check_stmt_symbols(&parsed.during, &known, None, t, &mut diags);
                check_stmt_symbols(&parsed.exit, &known, None, t, &mut diags);
                for (ev, stmts) in &parsed.on_event {
                    if !known.events.contains(ev) {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!("State '{}' handles undeclared event '{}'", st.name, ev),
                            target: t,
                        });
                    }
                    check_stmt_symbols(stmts, &known, None, t, &mut diags);
                }
                for (pred_expr, stmts) in &parsed.on_temporal {
                    check_expr_calls(pred_expr, &known, t, &mut diags);
                    let mut idents = HashSet::new();
                    collect_expr_idents(pred_expr, &mut idents);
                    for id in idents {
                        if !known.symbols.contains(&id) && !known.enums.contains(&id) {
                            diags.push(Diagnostic {
                                severity: Severity::Warning,
                                message: format!("State '{}' temporal guard uses undeclared symbol '{}'", st.name, id),
                                target: t,
                            });
                        }
                    }
                    check_stmt_symbols(stmts, &known, None, t, &mut diags);
                }
            }
            Err(e) => {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!("State '{}' action syntax error: {}", st.name, e),
                    target: DiagTarget::State(st.id),
                });
            }
        }
    }

    // 3. Transitions
    for tr in &chart.transitions {
        let t = DiagTarget::Transition(tr.id);
        if tr.is_inner {
            if let Some(Endpoint::State(src_id)) = tr.source {
                if chart.children_of(Some(src_id)).is_empty() {
                    let src_name = chart
                        .state(src_id)
                        .map(|s| s.name.as_str())
                        .unwrap_or("?");
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!(
                            "Inner transition from leaf state '{}' (has no substates)",
                            src_name
                        ),
                        target: t,
                    });
                }
            }
        }
        match parse_transition_label(&tr.label) {
            Ok(parsed) => {
                if let Some(ref ev) = parsed.event {
                    if !known.events.contains(ev) {
                        diags.push(Diagnostic {
                            severity: Severity::Warning,
                            message: format!("Transition references undeclared event '{}'", ev),
                            target: t,
                        });
                    }
                }
                if let Some(ref cond) = parsed.condition {
                    check_expr_calls(cond, &known, t, &mut diags);
                    let mut idents = HashSet::new();
                    collect_expr_idents(cond, &mut idents);
                    for id in idents {
                        if !known.symbols.contains(&id) && !known.enums.contains(&id) {
                            diags.push(Diagnostic {
                                severity: Severity::Warning,
                                message: format!("Transition guard uses undeclared symbol '{}'", id),
                                target: t,
                            });
                        }
                    }
                }
                check_stmt_symbols(&parsed.condition_action, &known, None, t, &mut diags);
                check_stmt_symbols(&parsed.transition_action, &known, None, t, &mut diags);
            }
            Err(e) => {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!("Transition label syntax error ('{}'): {}", tr.label, e),
                    target: t,
                });
            }
        }
    }

    // 3b. Unconditional outgoing transitions shadowing lower-priority siblings
    for st in &chart.states {
        let outgoing = chart.outgoing_transitions(Endpoint::State(st.id));
        for (idx, tr) in outgoing.iter().enumerate() {
            if idx + 1 >= outgoing.len() {
                break;
            }
            if let Ok(parsed) = parse_transition_label(&tr.label) {
                if parsed.event.is_none() && parsed.condition.is_none() {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!(
                            "Unconditional transition from '{}' shadows lower-priority outgoing transitions",
                            st.name
                        ),
                        target: DiagTarget::Transition(tr.id),
                    });
                }
            }
        }
    }

    // 3c. History / DeepHistory junctions with outgoing transitions
    for j in &chart.junctions {
        if matches!(j.kind, JunctionKind::History | JunctionKind::DeepHistory)
            && !chart
                .outgoing_transitions(Endpoint::Junction(j.id))
                .is_empty()
        {
            diags.push(Diagnostic {
                severity: Severity::Warning,
                message: "History junction should not have outgoing transitions".to_string(),
                target: DiagTarget::Junction(j.id),
            });
        }
    }

    // 4. Truth tables
    for tt in &chart.truth_tables {
        let t = DiagTarget::TruthTable(tt.id);
        for (idx, cond) in tt.conditions.iter().enumerate() {
            match parse_expr(&cond.expression) {
                Ok(expr) => {
                    check_expr_calls(&expr, &known, t, &mut diags);
                    let mut idents = HashSet::new();
                    collect_expr_idents(&expr, &mut idents);
                    for id in idents {
                        if !known.symbols.contains(&id) && !known.enums.contains(&id) {
                            diags.push(Diagnostic {
                                severity: Severity::Warning,
                                message: format!(
                                    "TruthTable '{}' condition C{} uses undeclared symbol '{}'",
                                    tt.name,
                                    idx + 1,
                                    id
                                ),
                                target: t,
                            });
                        }
                    }
                }
                Err(e) => {
                    diags.push(Diagnostic {
                        severity: Severity::Error,
                        message: format!("TruthTable '{}' condition C{} error: {}", tt.name, idx + 1, e),
                        target: t,
                    });
                }
            }
        }
        for (idx, act) in tt.actions.iter().enumerate() {
            match parse_stmts(&act.statements) {
                Ok(stmts) => {
                    check_stmt_symbols(&stmts, &known, None, t, &mut diags);
                }
                Err(e) => {
                    diags.push(Diagnostic {
                        severity: Severity::Error,
                        message: format!("TruthTable '{}' action A{} error: {}", tt.name, idx + 1, e),
                        target: t,
                    });
                }
            }
        }
        if let Some((cov, total)) = tt.check_completeness() {
            if cov < total {
                diags.push(Diagnostic {
                    severity: Severity::Warning,
                    message: format!(
                        "TruthTable '{}' is incomplete: covers {}/{} combinations",
                        tt.name, cov, total
                    ),
                    target: t,
                });
            }
        }
        for (col_idx, dec) in tt.decisions.iter().enumerate() {
            if dec.action_index >= tt.actions.len() {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!(
                        "TruthTable '{}' D{} references missing action #{}",
                        tt.name,
                        col_idx + 1,
                        dec.action_index + 1
                    ),
                    target: t,
                });
            }
        }
        // Check duplicate decision columns
        for i in 0..tt.decisions.len() {
            for j in (i + 1)..tt.decisions.len() {
                if tt.decisions[i].cells == tt.decisions[j].cells {
                    diags.push(Diagnostic {
                        severity: Severity::Warning,
                        message: format!(
                            "TruthTable '{}' decision D{} is shadowed by identical D{}",
                            tt.name,
                            j + 1,
                            i + 1
                        ),
                        target: t,
                    });
                }
            }
        }
    }

    // 5. Functions, Messages, Enums, Structs, and Symbol struct_type references
    let mut seen_func_names = HashSet::new();
    for func in &chart.functions {
        if !seen_func_names.insert(func.name.as_str()) {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!("Duplicate function name '{}'", func.name),
                target: DiagTarget::Chart,
            });
        }
        let mut seen_params = HashSet::new();
        for (pname, _) in &func.params {
            if pname == "self" || pname == "result" {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!(
                        "Function '{}' parameter cannot be named '{}'",
                        func.name, pname
                    ),
                    target: DiagTarget::Chart,
                });
            }
            if !seen_params.insert(pname.as_str()) {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!(
                        "Function '{}' has duplicate parameter '{}'",
                        func.name, pname
                    ),
                    target: DiagTarget::Chart,
                });
            }
        }
        match parse_stmts(&func.body) {
            Ok(stmts) => {
                let mut locals: HashSet<String> =
                    func.params.iter().map(|(p, _)| p.clone()).collect();
                locals.insert("result".to_string());
                check_stmt_symbols(&stmts, &known, Some(&locals), DiagTarget::Chart, &mut diags);
            }
            Err(e) => {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!("Function '{}' body syntax error: {}", func.name, e),
                    target: DiagTarget::Chart,
                });
            }
        }
    }

    for msg in &chart.messages {
        if msg.queue_capacity == 0 {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Message '{}' queue_capacity must be > 0",
                    msg.name
                ),
                target: DiagTarget::Chart,
            });
        } else if msg.queue_capacity > 65535 {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Message '{}' queue_capacity ({}) must be <= 65535",
                    msg.name, msg.queue_capacity
                ),
                target: DiagTarget::Chart,
            });
        }
    }

    let mut seen_type_names = HashSet::new();
    for edef in &chart.enums {
        if edef.name == "State" || edef.name == "Event" {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Enum '{}' uses reserved type name '{}'",
                    edef.name, edef.name
                ),
                target: DiagTarget::Chart,
            });
        }
        if !seen_type_names.insert(edef.name.as_str()) {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Type name '{}' collides with an existing enum or struct",
                    edef.name
                ),
                target: DiagTarget::Chart,
            });
        }
        let mut seen = HashSet::new();
        for (vname, _) in &edef.variants {
            if !seen.insert(vname.as_str()) {
                diags.push(Diagnostic {
                    severity: Severity::Warning,
                    message: format!(
                        "Enum '{}' has duplicate variant '{}'",
                        edef.name, vname
                    ),
                    target: DiagTarget::Chart,
                });
            }
        }
    }

    for sdef in &chart.structs {
        if sdef.name == "State" || sdef.name == "Event" {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Struct '{}' uses reserved type name '{}'",
                    sdef.name, sdef.name
                ),
                target: DiagTarget::Chart,
            });
        }
        if !seen_type_names.insert(sdef.name.as_str()) {
            diags.push(Diagnostic {
                severity: Severity::Error,
                message: format!(
                    "Type name '{}' collides with an existing enum or struct",
                    sdef.name
                ),
                target: DiagTarget::Chart,
            });
        }
        let mut seen = HashSet::new();
        for (fname, _) in &sdef.fields {
            if !seen.insert(fname.as_str()) {
                diags.push(Diagnostic {
                    severity: Severity::Warning,
                    message: format!(
                        "Struct '{}' has duplicate field '{}'",
                        sdef.name, fname
                    ),
                    target: DiagTarget::Chart,
                });
            }
        }
    }

    for sym in &chart.symbols {
        if let Some(ref sname) = sym.struct_type {
            if !known_structs.contains(sname) {
                diags.push(Diagnostic {
                    severity: Severity::Error,
                    message: format!(
                        "Symbol '{}' references unknown struct type '{}'",
                        sym.name, sname
                    ),
                    target: DiagTarget::Chart,
                });
            }
        }
    }

    diags
}
