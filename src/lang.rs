use std::collections::HashSet;

use crate::model::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Int(i64),
    Bool(bool),
    Ident(String),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    AddSet,
    SubSet,
    MulSet,
    DivSet,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Assign {
        target: String,
        op: AssignOp,
        expr: Expr,
    },
    Inc(String),
    Dec(String),
    Call {
        name: String,
        args: Vec<Expr>,
    },
    IndexAssign {
        name: String,
        index: Expr,
        op: AssignOp,
        value: Expr,
    },
    FieldAssign {
        target: String,
        field: String,
        op: AssignOp,
        value: Expr,
    },
    Return(Option<Expr>),
}

#[derive(Debug, Clone, Default)]
pub struct ParsedTransitionLabel {
    pub event: Option<String>,
    pub condition: Option<Expr>,
    pub condition_action: Vec<Stmt>,
    pub transition_action: Vec<Stmt>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedStateActions {
    pub entry: Vec<Stmt>,
    pub during: Vec<Stmt>,
    pub exit: Vec<Stmt>,
    pub on_event: Vec<(String, Vec<Stmt>)>,
    pub on_temporal: Vec<(Expr, Vec<Stmt>)>,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Number(f64),
    Int(i64),
    Bool(bool),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PlusPlus,
    MinusMinus,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    Return,
    Comma,
    Semi,
    Eof,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments // or %
        if (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') || b == b'%' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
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
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut j = i + 1;
                if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j].is_ascii_digit() {
                    is_float = true;
                    i = j;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let slice = &input[start..i];
            if is_float {
                let v: f64 = slice
                    .parse()
                    .map_err(|_| format!("Invalid float literal '{}'", slice))?;
                tokens.push(Token::Number(v));
            } else {
                let v: i64 = slice
                    .parse()
                    .map_err(|_| format!("Invalid integer literal '{}'", slice))?;
                tokens.push(Token::Int(v));
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &input[start..i];
            match ident {
                "true" => tokens.push(Token::Bool(true)),
                "false" => tokens.push(Token::Bool(false)),
                "return" => tokens.push(Token::Return),
                _ => tokens.push(Token::Ident(ident.to_string())),
            }
            continue;
        }
        let next = if i + 1 < bytes.len() {
            Some(bytes[i + 1])
        } else {
            None
        };
        match (b, next) {
            (b'+', Some(b'=')) => {
                tokens.push(Token::PlusEq);
                i += 2;
            }
            (b'+', Some(b'+')) => {
                tokens.push(Token::PlusPlus);
                i += 2;
            }
            (b'-', Some(b'=')) => {
                tokens.push(Token::MinusEq);
                i += 2;
            }
            (b'-', Some(b'-')) => {
                tokens.push(Token::MinusMinus);
                i += 2;
            }
            (b'*', Some(b'=')) => {
                tokens.push(Token::StarEq);
                i += 2;
            }
            (b'/', Some(b'=')) => {
                tokens.push(Token::SlashEq);
                i += 2;
            }
            (b'=', Some(b'=')) => {
                tokens.push(Token::EqEq);
                i += 2;
            }
            (b'!', Some(b'=')) | (b'~', Some(b'=')) => {
                tokens.push(Token::NotEq);
                i += 2;
            }
            (b'<', Some(b'=')) => {
                tokens.push(Token::Le);
                i += 2;
            }
            (b'>', Some(b'=')) => {
                tokens.push(Token::Ge);
                i += 2;
            }
            (b'&', Some(b'&')) => {
                tokens.push(Token::AndAnd);
                i += 2;
            }
            (b'|', Some(b'|')) => {
                tokens.push(Token::OrOr);
                i += 2;
            }
            (b'+', _) => {
                tokens.push(Token::Plus);
                i += 1;
            }
            (b'-', _) => {
                tokens.push(Token::Minus);
                i += 1;
            }
            (b'*', _) => {
                tokens.push(Token::Star);
                i += 1;
            }
            (b'/', _) => {
                tokens.push(Token::Slash);
                i += 1;
            }
            (b'%', _) => {
                tokens.push(Token::Percent);
                i += 1;
            }
            (b'=', _) => {
                tokens.push(Token::Eq);
                i += 1;
            }
            (b'<', _) => {
                tokens.push(Token::Lt);
                i += 1;
            }
            (b'>', _) => {
                tokens.push(Token::Gt);
                i += 1;
            }
            (b'!', _) | (b'~', _) => {
                tokens.push(Token::Bang);
                i += 1;
            }
            (b'(', _) => {
                tokens.push(Token::LParen);
                i += 1;
            }
            (b')', _) => {
                tokens.push(Token::RParen);
                i += 1;
            }
            (b'[', _) => {
                tokens.push(Token::LBracket);
                i += 1;
            }
            (b']', _) => {
                tokens.push(Token::RBracket);
                i += 1;
            }
            (b'.', _) => {
                tokens.push(Token::Dot);
                i += 1;
            }
            (b',', _) => {
                tokens.push(Token::Comma);
                i += 1;
            }
            (b';', _) => {
                tokens.push(Token::Semi);
                i += 1;
            }
            _ => {
                return Err(format!("Unexpected character '{}' in '{}'", b as char, input));
            }
        }
    }
    tokens.push(Token::Eof);
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn peek_next(&self) -> &Token {
        self.tokens.get(self.pos + 1).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek(), Token::OrOr) {
            self.advance();
            let rhs = self.parse_and()?;
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_eq()?;
        while matches!(self.peek(), Token::AndAnd) {
            self.advance();
            let rhs = self.parse_eq()?;
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let op = match self.peek() {
                Token::EqEq => BinOp::Eq,
                Token::NotEq => BinOp::Ne,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_cmp()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Token::Lt => BinOp::Lt,
                Token::Le => BinOp::Le,
                Token::Gt => BinOp::Gt,
                Token::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_add()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinOp::Add,
                Token::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinOp::Mul,
                Token::Slash => BinOp::Div,
                Token::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Token::Minus => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Token::Bang => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Token::LBracket => {
                    self.advance();
                    let index = self.parse_expr()?;
                    if !matches!(self.advance(), Token::RBracket) {
                        return Err("Expected ']' after index expression".to_string());
                    }
                    expr = Expr::Index(Box::new(expr), Box::new(index));
                }
                Token::Dot => {
                    self.advance();
                    match self.advance() {
                        Token::Ident(field) => {
                            expr = Expr::Field(Box::new(expr), field);
                        }
                        other => {
                            return Err(format!("Expected field name after '.', found {:?}", other));
                        }
                    }
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.advance() {
            Token::Number(n) => Ok(Expr::Number(n)),
            Token::Int(n) => Ok(Expr::Int(n)),
            Token::Bool(b) => Ok(Expr::Bool(b)),
            Token::Ident(name) => {
                if matches!(self.peek(), Token::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Token::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if matches!(self.peek(), Token::Comma) {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.advance(), Token::RParen) {
                        return Err(format!("Expected ')' after call to '{}'", name));
                    }
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            Token::LParen => {
                let expr = self.parse_expr()?;
                if !matches!(self.advance(), Token::RParen) {
                    return Err("Expected ')'".to_string());
                }
                Ok(expr)
            }
            other => Err(format!("Unexpected token {:?} in expression", other)),
        }
    }

    fn parse_assign_op(&mut self) -> Result<AssignOp, String> {
        match self.advance() {
            Token::Eq => Ok(AssignOp::Set),
            Token::PlusEq => Ok(AssignOp::AddSet),
            Token::MinusEq => Ok(AssignOp::SubSet),
            Token::StarEq => Ok(AssignOp::MulSet),
            Token::SlashEq => Ok(AssignOp::DivSet),
            other => Err(format!("Expected assignment operator, found {:?}", other)),
        }
    }

    fn parse_stmts(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        while !matches!(self.peek(), Token::Eof) {
            while matches!(self.peek(), Token::Semi) {
                self.advance();
            }
            if matches!(self.peek(), Token::Eof) {
                break;
            }
            let stmt = match self.peek().clone() {
                Token::Return => {
                    self.advance();
                    if matches!(self.peek(), Token::Semi | Token::Eof) {
                        Stmt::Return(None)
                    } else {
                        let expr = self.parse_expr()?;
                        Stmt::Return(Some(expr))
                    }
                }
                Token::Ident(name) => match self.peek_next() {
                    Token::Eq | Token::PlusEq | Token::MinusEq | Token::StarEq | Token::SlashEq => {
                        self.advance();
                        let op = self.parse_assign_op()?;
                        let expr = self.parse_expr()?;
                        Stmt::Assign {
                            target: name,
                            op,
                            expr,
                        }
                    }
                    Token::LBracket => {
                        self.advance();
                        self.advance();
                        let index = self.parse_expr()?;
                        if !matches!(self.advance(), Token::RBracket) {
                            return Err(format!("Expected ']' after index on '{}'", name));
                        }
                        let op = self.parse_assign_op()?;
                        let value = self.parse_expr()?;
                        Stmt::IndexAssign {
                            name,
                            index,
                            op,
                            value,
                        }
                    }
                    Token::Dot => {
                        self.advance();
                        self.advance();
                        let field = match self.advance() {
                            Token::Ident(f) => f,
                            other => {
                                return Err(format!(
                                    "Expected field name after '{}.', found {:?}",
                                    name, other
                                ));
                            }
                        };
                        let op = self.parse_assign_op()?;
                        let value = self.parse_expr()?;
                        Stmt::FieldAssign {
                            target: name,
                            field,
                            op,
                            value,
                        }
                    }
                    Token::PlusPlus => {
                        self.advance();
                        self.advance();
                        Stmt::Inc(name)
                    }
                    Token::MinusMinus => {
                        self.advance();
                        self.advance();
                        Stmt::Dec(name)
                    }
                    Token::LParen => {
                        self.advance();
                        self.advance();
                        let mut args = Vec::new();
                        if !matches!(self.peek(), Token::RParen) {
                            loop {
                                args.push(self.parse_expr()?);
                                if matches!(self.peek(), Token::Comma) {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                        }
                        if !matches!(self.advance(), Token::RParen) {
                            return Err(format!("Expected ')' after call to '{}'", name));
                        }
                        Stmt::Call { name, args }
                    }
                    other => {
                        return Err(format!(
                            "Expected assignment or call after '{}', found {:?}",
                            name, other
                        ));
                    }
                },
                other => return Err(format!("Expected statement, found {:?}", other)),
            };
            stmts.push(stmt);
            while matches!(self.peek(), Token::Semi) {
                self.advance();
            }
        }
        Ok(stmts)
    }
}

pub fn parse_expr(input: &str) -> Result<Expr, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Empty expression".to_string());
    }
    let tokens = tokenize(trimmed)?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_expr()?;
    if !matches!(parser.peek(), Token::Eof) {
        return Err(format!("Unexpected trailing token {:?}", parser.peek()));
    }
    Ok(expr)
}

pub fn parse_stmts(input: &str) -> Result<Vec<Stmt>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let tokens = tokenize(trimmed)?;
    let mut parser = Parser::new(tokens);
    parser.parse_stmts()
}

fn find_matching_delim(s: &str, start: usize, open: char, close: char) -> Result<usize, String> {
    let mut depth = 0usize;
    for (offset, ch) in s[start..].char_indices() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Ok(start + offset);
            }
        }
    }
    Err(format!("Unclosed '{}'", open))
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Splits a transition label into `(event, condition, cond_action, trans_action)`
/// by scanning at bracket/brace/paren depth 0.
pub fn split_transition_label_parts(
    input: &str,
) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return (None, None, None, None);
    }

    let mut slash_idx = None;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        match ch {
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            '/' if bracket_depth == 0 && brace_depth == 0 && paren_depth == 0 => {
                slash_idx = Some(idx);
                break;
            }
            _ => {}
        }
    }

    let (head, tail) = match slash_idx {
        Some(idx) => (trimmed[..idx].trim(), Some(trimmed[idx + 1..].trim())),
        None => (trimmed, None),
    };

    let trans_action = tail.and_then(|t| {
        let inner = if t.starts_with('{') {
            if let Ok(end) = find_matching_delim(t, 0, '{', '}') {
                t[1..end].trim()
            } else {
                t
            }
        } else {
            t
        };
        if inner.is_empty() {
            None
        } else {
            Some(inner.to_string())
        }
    });

    let mut rest = head;
    let mut cond_action = None;
    if let Some(brace_start) = rest.find('{') {
        if let Ok(brace_end) = find_matching_delim(rest, brace_start, '{', '}') {
            let inner = rest[brace_start + 1..brace_end].trim();
            if !inner.is_empty() {
                cond_action = Some(inner.to_string());
            }
            rest = rest[..brace_start].trim();
        }
    }

    let mut event = None;
    let mut condition = None;
    if let Some(br_start) = rest.find('[') {
        if let Ok(br_end) = find_matching_delim(rest, br_start, '[', ']') {
            let cond_str = rest[br_start + 1..br_end].trim();
            if !cond_str.is_empty() {
                condition = Some(cond_str.to_string());
            }
            let prefix = rest[..br_start].trim();
            if !prefix.is_empty() {
                event = Some(prefix.to_string());
            }
        }
    } else if !rest.is_empty() {
        if is_ident(rest) {
            event = Some(rest.to_string());
        } else {
            condition = Some(rest.to_string());
        }
    }

    (event, condition, cond_action, trans_action)
}

/// Parses Stateflow transition labels:
/// `[event] [ [condition] ] [ {cond_action} ] [ / {trans_action} | / trans_action ]`
/// Also accepts bare temporal predicates such as `after(3, tick)`.
pub fn parse_transition_label(input: &str) -> Result<ParsedTransitionLabel, String> {
    let mut out = ParsedTransitionLabel::default();
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(out);
    }

    // Split off `/ transition_action` at bracket depth 0.
    let mut slash_idx = None;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        match ch {
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            '/' if bracket_depth == 0 && brace_depth == 0 && paren_depth == 0 => {
                slash_idx = Some(idx);
                break;
            }
            _ => {}
        }
    }

    let (head, tail) = match slash_idx {
        Some(idx) => (&trimmed[..idx], Some(trimmed[idx + 1..].trim())),
        None => (trimmed, None),
    };

    if let Some(t) = tail {
        let inner = if t.starts_with('{') {
            let end = find_matching_delim(t, 0, '{', '}')?;
            if !t[end + 1..].trim().is_empty() {
                return Err("Unexpected text after '}' in transition action".to_string());
            }
            t[1..end].trim()
        } else {
            t
        };
        if !inner.is_empty() {
            out.transition_action = parse_stmts(inner)?;
        }
    }

    let mut rest = head.trim();
    // Optional {condition_action} at end of head
    if let Some(brace_start) = rest.find('{') {
        let brace_end = find_matching_delim(rest, brace_start, '{', '}')?;
        let after_brace = rest[brace_end + 1..].trim();
        if !after_brace.is_empty() {
            return Err(format!("Unexpected text after condition action: '{}'", after_brace));
        }
        let inner = rest[brace_start + 1..brace_end].trim();
        if !inner.is_empty() {
            out.condition_action = parse_stmts(inner)?;
        }
        rest = rest[..brace_start].trim();
    }

    // Optional [condition]
    if let Some(br_start) = rest.find('[') {
        let br_end = find_matching_delim(rest, br_start, '[', ']')?;
        let after_br = rest[br_end + 1..].trim();
        if !after_br.is_empty() {
            return Err(format!("Unexpected text after ']': '{}'", after_br));
        }
        let cond_str = rest[br_start + 1..br_end].trim();
        if !cond_str.is_empty() {
            out.condition = Some(parse_expr(cond_str)?);
        }
        let prefix = rest[..br_start].trim();
        if !prefix.is_empty() {
            if !is_ident(prefix) {
                return Err(format!("Invalid event name '{}'", prefix));
            }
            out.event = Some(prefix.to_string());
        }
    } else if !rest.is_empty() {
        if is_ident(rest) {
            out.event = Some(rest.to_string());
        } else {
            // Allow bare temporal predicate like `after(3, tick)`
            let expr = parse_expr(rest)?;
            out.condition = Some(expr);
        }
    }

    Ok(out)
}

/// Splits a comma-separated header at paren depth 0 so `on every(2, tick)` stays intact.
fn split_header_parts(header: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut paren_depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in header.char_indices() {
        match ch {
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            ',' if paren_depth == 0 => {
                parts.push(header[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(header[start..].trim());
    parts
}

/// Parses state action blocks (`entry:` / `en:`, `during:` / `du:`, `exit:` / `ex:`, `on <event>:`, `on every(...):`).
pub fn parse_state_actions(input: &str) -> Result<ParsedStateActions, String> {
    let mut out = ParsedStateActions::default();

    #[derive(Clone)]
    enum Section {
        Entry,
        During,
        Exit,
        OnEvent(String),
        OnTemporal(Expr),
    }

    let mut current: Vec<Section> = Vec::new();
    let mut buf = String::new();

    let flush = |secs: Vec<Section>, buf: &mut String, out: &mut ParsedStateActions| -> Result<(), String> {
        let text = buf.trim().to_string();
        buf.clear();
        if text.is_empty() {
            return Ok(());
        }
        let stmts = parse_stmts(&text)?;
        if secs.is_empty() {
            out.entry.extend(stmts);
            return Ok(());
        }
        for sec in secs {
            match sec {
                Section::Entry => out.entry.extend(stmts.clone()),
                Section::During => out.during.extend(stmts.clone()),
                Section::Exit => out.exit.extend(stmts.clone()),
                Section::OnEvent(ev) => {
                    if let Some((_, existing)) = out.on_event.iter_mut().find(|(e, _)| e == &ev) {
                        existing.extend(stmts.clone());
                    } else {
                        out.on_event.push((ev, stmts.clone()));
                    }
                }
                Section::OnTemporal(expr) => {
                    out.on_temporal.push((expr, stmts.clone()));
                }
            }
        }
        Ok(())
    };

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('%') {
            continue;
        }
        if let Some(colon_idx) = line.find(':') {
            let header = line[..colon_idx].trim();
            let rest = line[colon_idx + 1..].trim();
            let mut parsed_secs = Vec::new();
            let mut all_valid = !header.is_empty();
            for part in split_header_parts(header) {
                let lower = part.to_ascii_lowercase();
                let sec = match lower.as_str() {
                    "entry" | "en" => Some(Section::Entry),
                    "during" | "du" => Some(Section::During),
                    "exit" | "ex" => Some(Section::Exit),
                    _ if lower.starts_with("on ") => {
                        let ev = part[3..].trim();
                        if ev.contains('(') {
                            let expr = parse_expr(ev)?;
                            Some(Section::OnTemporal(expr))
                        } else {
                            if !is_ident(ev) {
                                return Err(format!("Invalid event name in 'on {}:'", ev));
                            }
                            Some(Section::OnEvent(ev.to_string()))
                        }
                    }
                    _ => None,
                };
                if let Some(s) = sec {
                    parsed_secs.push(s);
                } else {
                    all_valid = false;
                    break;
                }
            }
            if all_valid && !parsed_secs.is_empty() {
                flush(std::mem::take(&mut current), &mut buf, &mut out)?;
                current = parsed_secs;
                if !rest.is_empty() {
                    buf.push_str(rest);
                    buf.push('\n');
                }
                continue;
            }
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(current, &mut buf, &mut out)?;
    Ok(out)
}

pub trait EvalContext {
    fn get_var(&self, name: &str) -> Option<Value>;
    fn set_var(&mut self, name: &str, val: Value);
    fn has_changed(&self, name: &str) -> bool;
    fn is_state_active(&self, state_name: &str) -> bool;
    fn current_state_ticks(&self) -> u64;
    fn current_state_elapsed_sec(&self) -> f64;
    fn dt_sec(&self) -> f64;
    fn broadcast_event(&mut self, event_name: &str);
    fn call_truth_table(&mut self, name: &str) -> Option<Value>;
    fn current_state_event_count(&self, event_name: &str) -> u64;
    fn broadcast_directed_event(&mut self, event_name: &str, target_state: &str);
    fn was_state_entered(&self, state_name: &str) -> bool;
    fn was_state_exited(&self, state_name: &str) -> bool;
    fn current_event(&self) -> Option<&str>;

    fn get_array_elem(&self, name: &str, _idx: i64) -> Result<Value, String> {
        Err(format!("Array '{}' is not supported in this context", name))
    }
    fn set_array_elem(&mut self, name: &str, _idx: i64, _val: Value) -> Result<(), String> {
        Err(format!("Array '{}' cannot be mutated in this context", name))
    }
    fn get_struct_field(&self, target: &str, field: &str) -> Result<Value, String> {
        Err(format!(
            "Field '{}.{}' is not supported in this context",
            target, field
        ))
    }
    fn set_struct_field(&mut self, target: &str, field: &str, _val: Value) -> Result<(), String> {
        Err(format!(
            "Field '{}.{}' cannot be mutated in this context",
            target, field
        ))
    }
    fn resolve_enum(&self, _enum_name: &str, _variant: &str) -> Option<i64> {
        None
    }
    fn call_function(&mut self, _name: &str, _args: &[Value]) -> Option<Result<Value, String>> {
        None
    }
    fn send_message(&mut self, _msg: &str, _val: Value) -> bool {
        false
    }
    fn receive_message(&mut self, _msg: &str) -> Option<Value> {
        None
    }
    fn peek_message(&self, _msg: &str) -> Option<Value> {
        None
    }
    fn discard_message(&mut self, _msg: &str) -> bool {
        false
    }
    fn message_len(&self, _msg: &str) -> Option<i64> {
        None
    }
    fn has_message(&self, _msg: &str) -> Option<bool> {
        None
    }
}

pub fn eval_expr(expr: &Expr, ctx: &mut dyn EvalContext) -> Result<Value, String> {
    match expr {
        Expr::Number(n) => Ok(Value::Float(*n)),
        Expr::Int(n) => Ok(Value::Int(*n)),
        Expr::Bool(b) => Ok(Value::Bool(*b)),
        Expr::Ident(name) => ctx
            .get_var(name)
            .ok_or_else(|| format!("Undefined symbol '{}'", name)),
        Expr::Unary { op, expr } => {
            let v = eval_expr(expr, ctx)?;
            match op {
                UnOp::Neg => match v {
                    Value::Int(i) => Ok(Value::Int(i.wrapping_neg())),
                    _ => Ok(Value::Float(-v.as_f64())),
                },
                UnOp::Not => Ok(Value::Bool(!v.as_bool())),
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            if matches!(op, BinOp::And) {
                let l = eval_expr(lhs, ctx)?.as_bool();
                if !l {
                    return Ok(Value::Bool(false));
                }
                let r = eval_expr(rhs, ctx)?.as_bool();
                return Ok(Value::Bool(r));
            }
            if matches!(op, BinOp::Or) {
                let l = eval_expr(lhs, ctx)?.as_bool();
                if l {
                    return Ok(Value::Bool(true));
                }
                let r = eval_expr(rhs, ctx)?.as_bool();
                return Ok(Value::Bool(r));
            }
            let l = eval_expr(lhs, ctx)?;
            let r = eval_expr(rhs, ctx)?;
            match op {
                BinOp::Add => Ok(match (l, r) {
                    (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_add(b)),
                    _ => Value::Float(l.as_f64() + r.as_f64()),
                }),
                BinOp::Sub => Ok(match (l, r) {
                    (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_sub(b)),
                    _ => Value::Float(l.as_f64() - r.as_f64()),
                }),
                BinOp::Mul => Ok(match (l, r) {
                    (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_mul(b)),
                    _ => Value::Float(l.as_f64() * r.as_f64()),
                }),
                BinOp::Div => {
                    let denom = r.as_f64();
                    if denom.abs() < 1e-12 {
                        Ok(Value::Float(0.0))
                    } else {
                        Ok(Value::Float(l.as_f64() / denom))
                    }
                }
                BinOp::Mod => {
                    let denom = r.as_i64();
                    if denom == 0 {
                        Ok(Value::Int(0))
                    } else {
                        Ok(Value::Int(l.as_i64().checked_rem(denom).unwrap_or(0)))
                    }
                }
                BinOp::Eq => {
                    let lf = l.as_f64();
                    let rf = r.as_f64();
                    Ok(Value::Bool(!lf.is_nan() && !rf.is_nan() && (lf - rf).abs() < 1e-9))
                }
                BinOp::Ne => {
                    let lf = l.as_f64();
                    let rf = r.as_f64();
                    Ok(Value::Bool(lf.is_nan() || rf.is_nan() || (lf - rf).abs() >= 1e-9))
                }
                BinOp::Lt => Ok(Value::Bool(l.as_f64() < r.as_f64())),
                BinOp::Le => Ok(Value::Bool(l.as_f64() <= r.as_f64())),
                BinOp::Gt => Ok(Value::Bool(l.as_f64() > r.as_f64())),
                BinOp::Ge => Ok(Value::Bool(l.as_f64() >= r.as_f64())),
                BinOp::And | BinOp::Or => unreachable!(),
            }
        }
        Expr::Call { name, args } => eval_call(name, args, ctx),
        Expr::Index(base, index) => {
            let Expr::Ident(name) = base.as_ref() else {
                return Err("Index target must be an array identifier".to_string());
            };
            let idx = eval_expr(index, ctx)?.as_i64();
            ctx.get_array_elem(name, idx)
        }
        Expr::Field(base, field) => {
            let Expr::Ident(name) = base.as_ref() else {
                return Err("Field access target must be an identifier".to_string());
            };
            if let Some(val) = ctx.resolve_enum(name, field) {
                Ok(Value::Int(val))
            } else {
                ctx.get_struct_field(name, field)
            }
        }
    }
}

fn eval_call(name: &str, args: &[Expr], ctx: &mut dyn EvalContext) -> Result<Value, String> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "after" | "before" | "at" | "every" => {
            if args.len() != 2 {
                return Err(format!(
                    "{}() requires 2 arguments (count, tick|sec|event)",
                    name
                ));
            }
            let threshold = eval_expr(&args[0], ctx)?.as_f64();
            let raw_unit = match &args[1] {
                Expr::Ident(u) => u.as_str(),
                _ => {
                    return Err(
                        "Temporal unit must be 'tick', 'sec', or an event name".to_string(),
                    );
                }
            };
            enum TemporalBasis {
                Count(u64),
                Sec(f64),
            }
            let is_event_basis = !matches!(
                raw_unit.to_ascii_lowercase().as_str(),
                "tick" | "ticks" | "sec" | "s" | "secs"
            );
            let basis = match raw_unit.to_ascii_lowercase().as_str() {
                "tick" | "ticks" => TemporalBasis::Count(ctx.current_state_ticks()),
                "sec" | "s" | "secs" => TemporalBasis::Sec(ctx.current_state_elapsed_sec()),
                _ => TemporalBasis::Count(ctx.current_state_event_count(raw_unit)),
            };
            let res = match (lower.as_str(), basis) {
                ("after", TemporalBasis::Sec(elapsed)) => elapsed >= threshold - 1e-9,
                ("after", TemporalBasis::Count(cnt)) => (cnt as f64) >= threshold - 1e-9,
                ("before", TemporalBasis::Sec(elapsed)) => elapsed < threshold - 1e-9,
                ("before", TemporalBasis::Count(cnt)) => (cnt as f64) < threshold - 1e-9,
                ("at", TemporalBasis::Sec(elapsed)) => {
                    elapsed >= threshold - 1e-9 && (elapsed - ctx.dt_sec()) < threshold - 1e-9
                }
                ("at", TemporalBasis::Count(cnt)) => {
                    (!is_event_basis || ctx.current_event() == Some(raw_unit))
                        && ((cnt as f64) - threshold).abs() < 1e-6
                }
                ("every", TemporalBasis::Sec(elapsed)) => {
                    if threshold <= 0.0 {
                        false
                    } else {
                        let prev = (elapsed - ctx.dt_sec()).max(0.0);
                        (elapsed / threshold + 1e-9).floor() > (prev / threshold + 1e-9).floor()
                            && elapsed > 1e-9
                    }
                }
                ("every", TemporalBasis::Count(cnt)) => {
                    let n = threshold.round() as u64;
                    (!is_event_basis || ctx.current_event() == Some(raw_unit))
                        && n > 0
                        && cnt > 0
                        && cnt % n == 0
                }
                _ => unreachable!(),
            };
            Ok(Value::Bool(res))
        }
        "elapsed" => {
            let unit = args.first().and_then(|a| match a {
                Expr::Ident(u) => Some(u.to_ascii_lowercase()),
                _ => None,
            });
            if unit.as_deref() == Some("tick") || unit.as_deref() == Some("ticks") {
                Ok(Value::Int(ctx.current_state_ticks() as i64))
            } else {
                Ok(Value::Float(ctx.current_state_elapsed_sec()))
            }
        }
        "in" => {
            let Some(Expr::Ident(state_name)) = args.first() else {
                return Err("in() requires a state name".to_string());
            };
            Ok(Value::Bool(ctx.is_state_active(state_name)))
        }
        "enter" => {
            if args.len() != 1 {
                return Err("enter() requires 1 argument (state name)".to_string());
            }
            let Some(Expr::Ident(state_name)) = args.first() else {
                return Err("enter() requires a state name".to_string());
            };
            Ok(Value::Bool(ctx.was_state_entered(state_name)))
        }
        "exit" => {
            if args.len() != 1 {
                return Err("exit() requires 1 argument (state name)".to_string());
            }
            let Some(Expr::Ident(state_name)) = args.first() else {
                return Err("exit() requires a state name".to_string());
            };
            Ok(Value::Bool(ctx.was_state_exited(state_name)))
        }
        "abs" => {
            let v = eval_expr(args.first().ok_or("abs() needs 1 arg")?, ctx)?;
            Ok(Value::Float(v.as_f64().abs()))
        }
        "min" => {
            if args.len() != 2 {
                return Err("min() needs 2 args".to_string());
            }
            let a = eval_expr(&args[0], ctx)?.as_f64();
            let b = eval_expr(&args[1], ctx)?.as_f64();
            Ok(Value::Float(a.min(b)))
        }
        "max" => {
            if args.len() != 2 {
                return Err("max() needs 2 args".to_string());
            }
            let a = eval_expr(&args[0], ctx)?.as_f64();
            let b = eval_expr(&args[1], ctx)?.as_f64();
            Ok(Value::Float(a.max(b)))
        }
        "clamp" => {
            if args.len() != 3 {
                return Err("clamp() needs 3 args".to_string());
            }
            let v = eval_expr(&args[0], ctx)?.as_f64();
            let lo = eval_expr(&args[1], ctx)?.as_f64();
            let hi = eval_expr(&args[2], ctx)?.as_f64();
            if v.is_nan() || lo.is_nan() || hi.is_nan() {
                return Err("clamp() arguments must not be NaN".to_string());
            }
            let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
            Ok(Value::Float(v.clamp(lo, hi)))
        }
        "sin" => Ok(Value::Float(
            eval_expr(args.first().ok_or("sin() needs 1 arg")?, ctx)?
                .as_f64()
                .sin(),
        )),
        "cos" => Ok(Value::Float(
            eval_expr(args.first().ok_or("cos() needs 1 arg")?, ctx)?
                .as_f64()
                .cos(),
        )),
        "sqrt" => Ok(Value::Float(
            eval_expr(args.first().ok_or("sqrt() needs 1 arg")?, ctx)?
                .as_f64()
                .max(0.0)
                .sqrt(),
        )),
        "floor" => Ok(Value::Float(
            eval_expr(args.first().ok_or("floor() needs 1 arg")?, ctx)?
                .as_f64()
                .floor(),
        )),
        "haschanged" | "chg" => {
            let Some(Expr::Ident(var_name)) = args.first() else {
                return Err("hasChanged() requires a symbol name".to_string());
            };
            Ok(Value::Bool(ctx.has_changed(var_name)))
        }
        "ceil" => Ok(Value::Float(
            eval_expr(args.first().ok_or("ceil() needs 1 arg")?, ctx)?
                .as_f64()
                .ceil(),
        )),
        "send_msg" => {
            if args.len() != 2 {
                return Err("send_msg() requires 2 arguments (message, value)".to_string());
            }
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err("send_msg() first argument must be a message identifier".to_string());
            };
            let val = eval_expr(&args[1], ctx)?;
            Ok(Value::Bool(ctx.send_message(msg_name, val)))
        }
        "send" => match args {
            [Expr::Ident(ev)] => {
                ctx.broadcast_event(ev);
                Ok(Value::Bool(true))
            }
            [Expr::Ident(a_name), b_expr] => {
                if ctx.has_message(a_name).is_some() {
                    let b_val = eval_expr(b_expr, ctx)?;
                    Ok(Value::Bool(ctx.send_message(a_name, b_val)))
                } else {
                    match eval_expr(b_expr, ctx) {
                        Ok(b_val) => {
                            if ctx.send_message(a_name, b_val) {
                                Ok(Value::Bool(true))
                            } else if let Expr::Ident(target_state) = b_expr {
                                ctx.broadcast_directed_event(a_name, target_state);
                                Ok(Value::Bool(true))
                            } else {
                                Ok(Value::Bool(false))
                            }
                        }
                        Err(err) => {
                            if let Expr::Ident(target_state) = b_expr {
                                ctx.broadcast_directed_event(a_name, target_state);
                                Ok(Value::Bool(true))
                            } else {
                                Err(err)
                            }
                        }
                    }
                }
            }
            _ => Err("send() requires 1 or 2 arguments: send(Event), send(Event, TargetState), or send(Msg, Val)".to_string()),
        },
        "receive" => {
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err("receive() requires a message identifier".to_string());
            };
            if args.len() != 1 {
                return Err("receive() requires 1 argument".to_string());
            }
            Ok(ctx.receive_message(msg_name).unwrap_or(Value::Int(0)))
        }
        "peek" => {
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err("peek() requires a message identifier".to_string());
            };
            if args.len() != 1 {
                return Err("peek() requires 1 argument".to_string());
            }
            Ok(ctx.peek_message(msg_name).unwrap_or(Value::Int(0)))
        }
        "discard" => {
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err("discard() requires a message identifier".to_string());
            };
            if args.len() != 1 {
                return Err("discard() requires 1 argument".to_string());
            }
            Ok(Value::Bool(ctx.discard_message(msg_name)))
        }
        "length" => {
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err("length() requires a message identifier".to_string());
            };
            if args.len() != 1 {
                return Err("length() requires 1 argument".to_string());
            }
            Ok(Value::Int(ctx.message_len(msg_name).unwrap_or(0)))
        }
        "isvalid" | "has_msg" => {
            let Some(Expr::Ident(msg_name)) = args.first() else {
                return Err(format!("{}() requires a message identifier", name));
            };
            if args.len() != 1 {
                return Err(format!("{}() requires 1 argument", name));
            }
            Ok(Value::Bool(ctx.has_message(msg_name).unwrap_or(false)))
        }
        _ => {
            if let Some(val) = ctx.call_truth_table(name) {
                return Ok(val);
            }
            let mut evaluated_args = Vec::with_capacity(args.len());
            for a in args {
                evaluated_args.push(eval_expr(a, ctx)?);
            }
            if let Some(res) = ctx.call_function(name, &evaluated_args) {
                return res;
            }
            Err(format!("Unknown function '{}'", name))
        }
    }
}

fn apply_assign_op(cur: Value, op: AssignOp, rhs: Value) -> Value {
    match op {
        AssignOp::Set => rhs,
        AssignOp::AddSet => match (cur, rhs) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_add(b)),
            _ => Value::Float(cur.as_f64() + rhs.as_f64()),
        },
        AssignOp::SubSet => match (cur, rhs) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_sub(b)),
            _ => Value::Float(cur.as_f64() - rhs.as_f64()),
        },
        AssignOp::MulSet => match (cur, rhs) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_mul(b)),
            _ => Value::Float(cur.as_f64() * rhs.as_f64()),
        },
        AssignOp::DivSet => {
            let d = rhs.as_f64();
            if d.abs() < 1e-12 {
                Value::Float(0.0)
            } else {
                Value::Float(cur.as_f64() / d)
            }
        }
    }
}

pub fn exec_stmts(stmts: &[Stmt], ctx: &mut dyn EvalContext) -> Result<(), String> {
    exec_stmts_with_return(stmts, ctx).map(|_| ())
}

pub fn exec_stmts_with_return(
    stmts: &[Stmt],
    ctx: &mut dyn EvalContext,
) -> Result<Option<Value>, String> {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, op, expr } => {
                let rhs = eval_expr(expr, ctx)?;
                let new_val = if *op == AssignOp::Set {
                    rhs
                } else {
                    let cur = ctx.get_var(target).unwrap_or(Value::Float(0.0));
                    apply_assign_op(cur, *op, rhs)
                };
                ctx.set_var(target, new_val);
            }
            Stmt::IndexAssign {
                name,
                index,
                op,
                value,
            } => {
                let idx = eval_expr(index, ctx)?.as_i64();
                let rhs = eval_expr(value, ctx)?;
                let new_val = if *op == AssignOp::Set {
                    rhs
                } else {
                    let cur = ctx.get_array_elem(name, idx)?;
                    apply_assign_op(cur, *op, rhs)
                };
                ctx.set_array_elem(name, idx, new_val)?;
            }
            Stmt::FieldAssign {
                target,
                field,
                op,
                value,
            } => {
                let rhs = eval_expr(value, ctx)?;
                let new_val = if *op == AssignOp::Set {
                    rhs
                } else {
                    let cur = ctx.get_struct_field(target, field)?;
                    apply_assign_op(cur, *op, rhs)
                };
                ctx.set_struct_field(target, field, new_val)?;
            }
            Stmt::Inc(target) => {
                let cur = ctx.get_var(target).unwrap_or(Value::Int(0));
                let next = match cur {
                    Value::Int(i) => Value::Int(i.wrapping_add(1)),
                    _ => Value::Float(cur.as_f64() + 1.0),
                };
                ctx.set_var(target, next);
            }
            Stmt::Dec(target) => {
                let cur = ctx.get_var(target).unwrap_or(Value::Int(0));
                let next = match cur {
                    Value::Int(i) => Value::Int(i.wrapping_sub(1)),
                    _ => Value::Float(cur.as_f64() - 1.0),
                };
                ctx.set_var(target, next);
            }
            Stmt::Call { name, args } => {
                let _ = eval_call(name, args, ctx)?;
            }
            Stmt::Return(opt_expr) => {
                let val = match opt_expr {
                    Some(e) => eval_expr(e, ctx)?,
                    None => ctx.get_var("result").unwrap_or(Value::Int(0)),
                };
                return Ok(Some(val));
            }
        }
    }
    Ok(None)
}

/// Collects symbol identifiers referenced in an expression (excluding function names, message names, and temporal units).
pub fn collect_expr_idents(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Ident(s) => {
            out.insert(s.clone());
        }
        Expr::Unary { expr, .. } => collect_expr_idents(expr, out),
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_idents(lhs, out);
            collect_expr_idents(rhs, out);
        }
        Expr::Index(base, idx) => {
            collect_expr_idents(base, out);
            collect_expr_idents(idx, out);
        }
        Expr::Field(base, _) => {
            collect_expr_idents(base, out);
        }
        Expr::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            if matches!(lower.as_str(), "after" | "before" | "at" | "every") {
                if let Some(first) = args.first() {
                    collect_expr_idents(first, out);
                }
            } else if matches!(lower.as_str(), "send_msg" | "send") {
                for a in args.iter().skip(1) {
                    collect_expr_idents(a, out);
                }
            } else if !matches!(
                lower.as_str(),
                "in" | "enter"
                    | "exit"
                    | "elapsed"
                    | "receive"
                    | "peek"
                    | "discard"
                    | "length"
                    | "isvalid"
                    | "has_msg"
            ) {
                for a in args {
                    collect_expr_idents(a, out);
                }
            }
        }
        Expr::Number(_) | Expr::Int(_) | Expr::Bool(_) => {}
    }
}

/// Collects symbol identifiers referenced in a statement (excluding function names, message names, and temporal units).
pub fn collect_stmt_idents(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::Assign { target, expr, .. } => {
            out.insert(target.clone());
            collect_expr_idents(expr, out);
        }
        Stmt::Inc(target) | Stmt::Dec(target) => {
            out.insert(target.clone());
        }
        Stmt::IndexAssign {
            name, index, value, ..
        } => {
            out.insert(name.clone());
            collect_expr_idents(index, out);
            collect_expr_idents(value, out);
        }
        Stmt::FieldAssign { target, value, .. } => {
            out.insert(target.clone());
            collect_expr_idents(value, out);
        }
        Stmt::Return(opt_expr) => {
            if let Some(expr) = opt_expr {
                collect_expr_idents(expr, out);
            }
        }
        Stmt::Call { name, args } => {
            let lower = name.to_ascii_lowercase();
            if matches!(lower.as_str(), "send_msg" | "send") {
                for a in args.iter().skip(1) {
                    collect_expr_idents(a, out);
                }
            } else if !matches!(
                lower.as_str(),
                "receive" | "peek" | "discard" | "length" | "isvalid" | "has_msg"
            ) {
                for a in args {
                    collect_expr_idents(a, out);
                }
            }
        }
    }
}
