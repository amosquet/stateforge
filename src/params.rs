use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::model::{Chart, DataType, Symbol, SymbolScope, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedParameter {
    pub name: String,
    pub value: Value,
    pub data_type: DataType,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParamImportReport {
    pub updated: usize,
    pub added: usize,
    pub parsed_total: usize,
    pub source_files: Vec<String>,
}

/// Strips MATLAB `% ...` comments and `%{ ... %}` block comments, and joins `...` continuations.
fn preprocess_matlab(source: &str) -> Vec<String> {
    let mut logical_lines = Vec::new();
    let mut current = String::new();
    let mut in_block_comment = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed == "%}" {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed == "%{" {
            in_block_comment = true;
            continue;
        }

        // Strip single-line comments outside of single/double-quoted strings.
        let mut clean = String::new();
        let mut chars = raw_line.chars().peekable();
        let mut in_single = false;
        let mut in_double = false;
        let mut continued = false;

        while let Some(ch) = chars.next() {
            if ch == '\'' && !in_double {
                in_single = !in_single;
                clean.push(ch);
            } else if ch == '"' && !in_single {
                in_double = !in_double;
                clean.push(ch);
            } else if !in_single && !in_double && ch == '%' {
                break;
            } else if !in_single && !in_double && ch == '.' {
                let mut look = chars.clone();
                if look.next() == Some('.') && look.next() == Some('.') {
                    continued = true;
                    break;
                }
                clean.push(ch);
            } else {
                clean.push(ch);
            }
        }

        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(clean.trim());

        if !continued {
            if !current.trim().is_empty() {
                logical_lines.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if !current.trim().is_empty() {
        logical_lines.push(current);
    }

    // Split top-level semicolons (ignoring those inside (), [], {}, or quotes).
    let mut stmts = Vec::new();
    for line in logical_lines {
        let mut buf = String::new();
        let mut depth = 0i32;
        let mut in_single = false;
        let mut in_double = false;
        for ch in line.chars() {
            if ch == '\'' && !in_double {
                in_single = !in_single;
                buf.push(ch);
            } else if ch == '"' && !in_single {
                in_double = !in_double;
                buf.push(ch);
            } else if !in_single && !in_double {
                match ch {
                    '(' | '[' | '{' => {
                        depth += 1;
                        buf.push(ch);
                    }
                    ')' | ']' | '}' => {
                        depth = (depth - 1).max(0);
                        buf.push(ch);
                    }
                    ';' if depth == 0 => {
                        let s = buf.trim().to_string();
                        if !s.is_empty() {
                            stmts.push(s);
                        }
                        buf.clear();
                    }
                    _ => buf.push(ch),
                }
            } else {
                buf.push(ch);
            }
        }
        let s = buf.trim().to_string();
        if !s.is_empty() {
            stmts.push(s);
        }
    }
    stmts
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if matches!(
        s,
        "if" | "else"
            | "elseif"
            | "end"
            | "for"
            | "while"
            | "switch"
            | "case"
            | "otherwise"
            | "function"
            | "return"
            | "try"
            | "catch"
            | "global"
            | "persistent"
            | "clear"
    ) {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn find_assignment_eq(stmt: &str) -> Option<usize> {
    let bytes = stmt.as_bytes();
    let mut depth = 0i32;
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double {
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = (depth - 1).max(0),
                b'=' if depth == 0 => {
                    let prev = i.checked_sub(1).map(|p| bytes[p]);
                    let next = bytes.get(i + 1).copied();
                    let is_comparison = matches!(prev, Some(b'=' | b'~' | b'<' | b'>'))
                        || matches!(next, Some(b'='));
                    if !is_comparison {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn parse_matlab_type_hint(raw: &str) -> Option<DataType> {
    let s = raw.trim().trim_matches('\'').trim_matches('"').to_ascii_lowercase();
    match s.as_str() {
        "double" | "single" | "float" | "f32" | "f64" => Some(DataType::Float),
        "boolean" | "bool" | "logical" => Some(DataType::Bool),
        "int8" | "uint8" | "int16" | "uint16" | "int32" | "uint32" | "int64" | "uint64" | "int" => {
            Some(DataType::Int)
        }
        _ => None,
    }
}

fn coerce_value(val: Value, dt: DataType) -> Value {
    match (val, dt) {
        (Value::Float(v), DataType::Float) => Value::Float(v),
        (Value::Int(v), DataType::Float) => Value::Float(v as f64),
        (Value::Bool(v), DataType::Float) => Value::Float(if v { 1.0 } else { 0.0 }),
        (Value::Int(v), DataType::Int) => Value::Int(v),
        (Value::Float(v), DataType::Int) => Value::Int(v.round() as i64),
        (Value::Bool(v), DataType::Int) => Value::Int(if v { 1 } else { 0 }),
        (Value::Bool(v), DataType::Bool) => Value::Bool(v),
        (Value::Int(v), DataType::Bool) => Value::Bool(v != 0),
        (Value::Float(v), DataType::Bool) => Value::Bool(v != 0.0),
    }
}

#[derive(Debug, Clone, Copy)]
enum ExprVal {
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl ExprVal {
    fn as_f64(self) -> f64 {
        match self {
            ExprVal::Int(i) => i as f64,
            ExprVal::Float(f) => f,
            ExprVal::Bool(b) => {
                if b {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    fn into_typed(self) -> (Value, DataType) {
        match self {
            ExprVal::Int(i) => (Value::Int(i), DataType::Int),
            ExprVal::Float(f) => (Value::Float(f), DataType::Float),
            ExprVal::Bool(b) => (Value::Bool(b), DataType::Bool),
        }
    }
}

#[derive(Debug, Clone)]
enum Tok {
    Int(i64),
    Float(f64),
    Bool(bool),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
}

fn tokenize_expr(s: &str) -> Option<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut is_float = false;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'.' {
                    is_float = true;
                    i += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
                    is_float = true;
                    i += 1;
                    if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                        i += 1;
                    }
                    let exp_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == exp_start {
                        return None;
                    }
                }
                let raw = &s[start..i];
                if raw == "." {
                    return None;
                }
                if is_float {
                    out.push(Tok::Float(raw.parse::<f64>().ok()?));
                } else if let Ok(v) = raw.parse::<i64>() {
                    out.push(Tok::Int(v));
                } else {
                    out.push(Tok::Float(raw.parse::<f64>().ok()?));
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let ident = &s[start..i];
                match ident {
                    "true" => out.push(Tok::Bool(true)),
                    "false" => out.push(Tok::Bool(false)),
                    "pi" => out.push(Tok::Float(std::f64::consts::PI)),
                    _ => out.push(Tok::Ident(ident.to_string())),
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

struct ExprParser<'a> {
    toks: &'a [Tok],
    pos: usize,
    env: &'a HashMap<String, ParsedParameter>,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn parse_add(&mut self) -> Option<ExprVal> {
        let mut lhs = self.parse_mul()?;
        while let Some(op) = self.peek().cloned() {
            match op {
                Tok::Plus => {
                    self.pos += 1;
                    let rhs = self.parse_mul()?;
                    lhs = match (lhs, rhs) {
                        (ExprVal::Int(a), ExprVal::Int(b)) => ExprVal::Int(a.saturating_add(b)),
                        _ => ExprVal::Float(lhs.as_f64() + rhs.as_f64()),
                    };
                }
                Tok::Minus => {
                    self.pos += 1;
                    let rhs = self.parse_mul()?;
                    lhs = match (lhs, rhs) {
                        (ExprVal::Int(a), ExprVal::Int(b)) => ExprVal::Int(a.saturating_sub(b)),
                        _ => ExprVal::Float(lhs.as_f64() - rhs.as_f64()),
                    };
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_mul(&mut self) -> Option<ExprVal> {
        let mut lhs = self.parse_pow()?;
        while let Some(op) = self.peek().cloned() {
            match op {
                Tok::Star => {
                    self.pos += 1;
                    let rhs = self.parse_pow()?;
                    lhs = match (lhs, rhs) {
                        (ExprVal::Int(a), ExprVal::Int(b)) => ExprVal::Int(a.saturating_mul(b)),
                        _ => ExprVal::Float(lhs.as_f64() * rhs.as_f64()),
                    };
                }
                Tok::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_pow()?;
                    let denom = rhs.as_f64();
                    if denom == 0.0 {
                        return None;
                    }
                    lhs = ExprVal::Float(lhs.as_f64() / denom);
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_pow(&mut self) -> Option<ExprVal> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.pos += 1;
            let exp = self.parse_pow()?;
            Some(ExprVal::Float(base.as_f64().powf(exp.as_f64())))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<ExprVal> {
        match self.peek() {
            Some(Tok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Tok::Minus) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                Some(match v {
                    ExprVal::Int(i) => ExprVal::Int(i.saturating_neg()),
                    ExprVal::Float(f) => ExprVal::Float(-f),
                    ExprVal::Bool(b) => ExprVal::Int(if b { -1 } else { 0 }),
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<ExprVal> {
        match self.peek()?.clone() {
            Tok::Int(v) => {
                self.pos += 1;
                Some(ExprVal::Int(v))
            }
            Tok::Float(v) => {
                self.pos += 1;
                Some(ExprVal::Float(v))
            }
            Tok::Bool(v) => {
                self.pos += 1;
                Some(ExprVal::Bool(v))
            }
            Tok::LParen => {
                self.pos += 1;
                let v = self.parse_add()?;
                if !matches!(self.peek(), Some(Tok::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            Tok::Ident(name) => {
                self.pos += 1;
                // Handle scalar type-cast wrappers: single(x), double(x), int32(x), boolean(x), etc.
                if matches!(self.peek(), Some(Tok::LParen)) {
                    let cast_dt = parse_matlab_type_hint(&name)?;
                    self.pos += 1;
                    let inner = self.parse_add()?;
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        return None;
                    }
                    self.pos += 1;
                    let (v, _) = inner.into_typed();
                    return Some(match coerce_value(v, cast_dt) {
                        Value::Int(i) => ExprVal::Int(i),
                        Value::Float(f) => ExprVal::Float(f),
                        Value::Bool(b) => ExprVal::Bool(b),
                    });
                }
                let existing = self.env.get(&name)?;
                Some(match existing.value {
                    Value::Int(i) => ExprVal::Int(i),
                    Value::Float(f) => ExprVal::Float(f),
                    Value::Bool(b) => ExprVal::Bool(b),
                })
            }
            _ => None,
        }
    }
}

fn eval_matlab_scalar(expr: &str, env: &HashMap<String, ParsedParameter>) -> Option<(Value, DataType)> {
    let trimmed = expr.trim();
    // Unwrap `Simulink.Parameter(expr)`
    if let Some(rest) = trimmed.strip_prefix("Simulink.Parameter") {
        let rest = rest.trim();
        if let Some(inner) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            if inner.trim().is_empty() {
                return Some((Value::Float(0.0), DataType::Float));
            }
            return eval_matlab_scalar(inner, env);
        }
        if rest.is_empty() {
            return Some((Value::Float(0.0), DataType::Float));
        }
    }
    let toks = tokenize_expr(trimmed)?;
    if toks.is_empty() {
        return None;
    }
    let mut parser = ExprParser {
        toks: &toks,
        pos: 0,
        env,
    };
    let val = parser.parse_add()?;
    if parser.pos != toks.len() {
        return None;
    }
    let (v, dt) = val.into_typed();
    if let Value::Float(f) = v {
        if !f.is_finite() {
            return None;
        }
    }
    Some((v, dt))
}

/// Parses scalar parameters and `Simulink.Parameter` definitions from MATLAB `.m` source code.
pub fn parse_matlab_params(source: &str) -> Vec<ParsedParameter> {
    let stmts = preprocess_matlab(source);
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, ParsedParameter> = HashMap::new();

    for stmt in stmts {
        let Some(eq_idx) = find_assignment_eq(&stmt) else {
            continue;
        };
        let lhs = stmt[..eq_idx].trim();
        let rhs = stmt[eq_idx + 1..].trim();
        if lhs.is_empty() || rhs.is_empty() {
            continue;
        }

        // Handle `ParamName.Value = ...`, `ParamName.DataType = '...'`, `.Min`, `.Max`
        if let Some((base, field)) = lhs.split_once('.') {
            let base = base.trim();
            let field = field.trim();
            if !is_valid_ident(base) {
                continue;
            }
            match field {
                "Value" => {
                    if let Some((val, dt)) = eval_matlab_scalar(rhs, &map) {
                        if let Some(entry) = map.get_mut(base) {
                            let target_dt = if entry.data_type == DataType::Float && dt == DataType::Int {
                                dt
                            } else {
                                entry.data_type
                            };
                            entry.value = coerce_value(val, target_dt);
                            entry.data_type = target_dt;
                        } else {
                            order.push(base.to_string());
                            map.insert(
                                base.to_string(),
                                ParsedParameter {
                                    name: base.to_string(),
                                    value: val,
                                    data_type: dt,
                                    min: None,
                                    max: None,
                                },
                            );
                        }
                    }
                }
                "DataType" => {
                    if let Some(dt) = parse_matlab_type_hint(rhs) {
                        if let Some(entry) = map.get_mut(base) {
                            entry.value = coerce_value(entry.value, dt);
                            entry.data_type = dt;
                        }
                    }
                }
                "Min" => {
                    if let Some((val, _)) = eval_matlab_scalar(rhs, &map) {
                        if let Some(entry) = map.get_mut(base) {
                            entry.min = Some(val.as_f64());
                        }
                    }
                }
                "Max" => {
                    if let Some((val, _)) = eval_matlab_scalar(rhs, &map) {
                        if let Some(entry) = map.get_mut(base) {
                            entry.max = Some(val.as_f64());
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        if !is_valid_ident(lhs) {
            continue;
        }
        if let Some((val, dt)) = eval_matlab_scalar(rhs, &map) {
            if !map.contains_key(lhs) {
                order.push(lhs.to_string());
            }
            map.insert(
                lhs.to_string(),
                ParsedParameter {
                    name: lhs.to_string(),
                    value: val,
                    data_type: dt,
                    min: None,
                    max: None,
                },
            );
        }
    }

    order
        .into_iter()
        .filter_map(|name| map.remove(&name))
        .collect()
}

pub fn parse_matlab_params_file(path: &Path) -> Result<Vec<ParsedParameter>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    Ok(parse_matlab_params(&raw))
}

/// Applies parsed `.m` parameters to a `Chart`.
/// If `add_missing` is true, parameters not already present in `chart.symbols` are added
/// with `SymbolScope::Parameter`. If false, only existing `Parameter` symbols are updated.
pub fn apply_params_to_chart(
    chart: &mut Chart,
    params: &[ParsedParameter],
    add_missing: bool,
    source_label: Option<String>,
) -> ParamImportReport {
    let mut report = ParamImportReport {
        parsed_total: params.len(),
        ..Default::default()
    };
    if let Some(src) = source_label {
        report.source_files.push(src);
    }

    for p in params {
        if let Some(sym) = chart.symbols.iter_mut().find(|s| s.name == p.name) {
            if add_missing || sym.scope == SymbolScope::Parameter {
                sym.data_type = p.data_type;
                sym.initial_value = coerce_value(p.value, p.data_type);
                if p.min.is_some() {
                    sym.min = p.min;
                }
                if p.max.is_some() {
                    sym.max = p.max;
                }
                report.updated += 1;
            }
        } else if add_missing {
            chart.symbols.push(Symbol {
                name: p.name.clone(),
                scope: SymbolScope::Parameter,
                data_type: p.data_type,
                initial_value: p.value,
                min: p.min,
                max: p.max,
                array_len: None,
                struct_type: None,
            });
            report.added += 1;
        }
    }

    report
}

/// Discovers companion `.m` scripts alongside an imported `.slx` file and applies any matching
/// `Parameter` symbol values to `chart`.
pub fn apply_companion_m_files_for_slx(slx_path: &Path, chart: &mut Chart) -> ParamImportReport {
    let mut total = ParamImportReport::default();
    let Some(parent) = slx_path.parent() else {
        return total;
    };
    let mut dirs_to_scan: Vec<PathBuf> = vec![parent.to_path_buf()];
    for sub in ["Data", "data", "Params", "params", "Scripts", "scripts"] {
        let candidate = parent.join(sub);
        if candidate.is_dir() {
            dirs_to_scan.push(candidate);
        }
    }

    let mut m_files: Vec<PathBuf> = Vec::new();
    for dir in dirs_to_scan {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.filter_map(|e| e.ok()) {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("m") {
                    m_files.push(p);
                }
            }
        }
    }
    m_files.sort();

    for m_path in m_files {
        if let Ok(params) = parse_matlab_params_file(&m_path) {
            if params.is_empty() {
                continue;
            }
            let r = apply_params_to_chart(chart, &params, false, None);
            if r.updated > 0 {
                total.updated += r.updated;
                total.parsed_total += r.parsed_total;
                if let Some(name) = m_path.file_name().and_then(|s| s.to_str()) {
                    total.source_files.push(name.to_string());
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_expressions_casts_and_simulink_parameters() {
        let src = r#"
            % Sample MATLAB init script
            %{
            ignored = 999;
            %}
            Fs = 1000;
            Ts = 1 / Fs;
            MAX_PRESSURE = int32(40);
            enable_alarm = true;
            gain = -2.5e-3;
            multi = 10 + ...
                20 * 2;

            K_p = Simulink.Parameter(1.25);
            K_p.Min = 0.0;
            K_p.Max = 10.0;

            ModeFlag = Simulink.Parameter;
            ModeFlag.Value = 1;
            ModeFlag.DataType = 'boolean';

            % Unsupported expressions should be skipped gracefully
            vec = [1 2 3];
            title_str = 'Ventilator';
            if enable_alarm
                disp('ok');
            end
        "#;

        let params = parse_matlab_params(src);
        let by_name: HashMap<_, _> = params.iter().map(|p| (p.name.as_str(), p)).collect();

        assert_eq!(by_name["Fs"].value, Value::Int(1000));
        assert_eq!(by_name["Ts"].value, Value::Float(0.001));
        assert_eq!(by_name["MAX_PRESSURE"].value, Value::Int(40));
        assert_eq!(by_name["enable_alarm"].value, Value::Bool(true));
        assert_eq!(by_name["gain"].value, Value::Float(-0.0025));
        assert_eq!(by_name["multi"].value, Value::Int(50));
        assert_eq!(by_name["K_p"].value, Value::Float(1.25));
        assert_eq!(by_name["K_p"].min, Some(0.0));
        assert_eq!(by_name["K_p"].max, Some(10.0));
        assert_eq!(by_name["ModeFlag"].value, Value::Bool(true));
        assert_eq!(by_name["ModeFlag"].data_type, DataType::Bool);
        assert!(!by_name.contains_key("ignored"));
        assert!(!by_name.contains_key("vec"));
    }

    #[test]
    fn parses_verbose_simulink_parameter_style_from_real_projects() {
        // Mirrors mathworks/Simscape-Medical-Ventilator controlParams.m
        let src = "inhaleValveMax = Simulink.Parameter;\r\n\
            inhaleValveMax.Value = 0.4;\r\n\
            inhaleValveMax.CoderInfo.StorageClass = 'Auto';\r\n\
            inhaleValveMax.Description = 'Maximum inhale valve opening command';\r\n\
            inhaleValveMax.DataType = 'auto';\r\n\
            inhaleValveMax.Min = [];\r\n\
            inhaleValveMax.Max = [];\r\n\
            inhaleValveMax.DocUnits = '';\r\n\
            deltaDriftClosed = Simulink.Parameter;\r\n\
            deltaDriftClosed.Value = 0.1; \r\n";
        let params = parse_matlab_params(src);
        let by_name: HashMap<_, _> = params.iter().map(|p| (p.name.as_str(), p)).collect();
        assert_eq!(by_name["inhaleValveMax"].value, Value::Float(0.4));
        assert_eq!(by_name["inhaleValveMax"].min, None);
        assert_eq!(by_name["deltaDriftClosed"].value, Value::Float(0.1));
    }

    #[test]
    fn applies_params_to_chart_and_companion_m_files() {
        let mut chart = Chart::blank();
        chart.symbols.push(Symbol {
            name: "Ts".into(),
            scope: SymbolScope::Parameter,
            data_type: DataType::Float,
            initial_value: Value::Float(0.5),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "temp".into(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(20.0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });

        let params = parse_matlab_params("Ts = 0.02; temp = 99; MAX_P = 45;");
        // Companion mode (add_missing = false): only updates existing Parameter symbols
        let r1 = apply_params_to_chart(&mut chart, &params, false, None);
        assert_eq!(r1.updated, 1);
        assert_eq!(r1.added, 0);
        assert_eq!(chart.symbols[0].initial_value, Value::Float(0.02));
        assert_eq!(chart.symbols[1].initial_value, Value::Float(20.0));

        // Explicit import mode (add_missing = true): updates and adds new Parameter symbols
        let r2 = apply_params_to_chart(&mut chart, &params, true, Some("init.m".into()));
        assert_eq!(r2.added, 1);
        assert!(chart
            .symbols
            .iter()
            .any(|s| s.name == "MAX_P" && s.scope == SymbolScope::Parameter && s.initial_value == Value::Int(45)));
    }
}
