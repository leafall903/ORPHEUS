//! Recursive-descent parser for authentic Overwatch 1 Workshop script text.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::{
    ast::{
        WorkshopAction, WorkshopBinOp, WorkshopEventKind, WorkshopExpr, WorkshopProgram,
        WorkshopRule, WorkshopTeamFilter, WorkshopUnaryOp,
    },
    parser_actions::parse_action_stmt,
    validate::validate_rule,
};

const MAX_EXPR_DEPTH: usize = 64;
const MAX_EXPR_LINKS: usize = 256;

const HYPHEN_PREFIXES: &[&str] = &[
    "built", "in", "off", "first", "third", "line", "pre", "co", "auto", "sub", "anti", "multi",
    "non", "self", "re", "un", "if", "then",
];

#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum WorkshopParseError {
    #[error("workshop parse error at line {line} (byte {offset}): {message}")]
    Syntax {
        line: usize,
        offset: usize,
        message: String,
    },
}

pub(crate) fn line_number_at(source: &str, offset: usize) -> usize {
    let clamped = offset.min(source.len());
    source.as_bytes()[..clamped]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

pub(crate) fn syntax_err(
    source: &str,
    offset: usize,
    message: impl Into<String>,
) -> WorkshopParseError {
    WorkshopParseError::Syntax {
        line: line_number_at(source, offset),
        offset,
        message: message.into(),
    }
}

/// Parse an Overwatch 1 Workshop script source string into a `WorkshopProgram`.
pub fn parse_workshop(source: &str) -> Result<WorkshopProgram, WorkshopParseError> {
    let mut parser = Parser::new(source);
    parser.parse_program()
}

pub(crate) struct Parser<'a> {
    src: &'a str,
    pos: usize,
    end: usize,
    /// Nesting of the expression being read, and its chained operators.
    depth: usize,
    links: usize,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            end: src.len(),
            depth: 0,
            links: 0,
        }
    }

    pub(crate) fn new_slice(src: &'a str, start: usize, end: usize) -> Self {
        let clamped_end = end.min(src.len());
        let clamped_start = start.min(clamped_end);
        Self {
            src,
            pos: clamped_start,
            end: clamped_end,
            depth: 0,
            links: 0,
        }
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    fn err(&self, offset: usize, message: impl Into<String>) -> WorkshopParseError {
        syntax_err(self.src, offset, message)
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..self.end]
    }

    pub(crate) fn eof(&self) -> bool {
        self.pos >= self.end
    }

    pub(crate) fn skip_ws(&mut self) {
        loop {
            let rest = self.rest();
            if let Some(ch) = rest.chars().next() {
                if ch.is_whitespace() {
                    self.pos += ch.len_utf8();
                    continue;
                }
            }
            if rest.starts_with("//") {
                if let Some(nl) = rest.find('\n') {
                    self.pos += nl + 1;
                } else {
                    self.pos = self.end;
                }
                continue;
            }
            if let Some(stripped) = rest.strip_prefix("/*") {
                if let Some(end) = stripped.find("*/") {
                    self.pos += 2 + end + 2;
                } else {
                    self.pos = self.end;
                }
                continue;
            }
            break;
        }
    }

    fn peek_char(&mut self) -> Option<char> {
        self.skip_ws();
        self.rest().chars().next()
    }

    fn consume_char(&mut self, expected: char) -> Result<(), WorkshopParseError> {
        self.skip_ws();
        if self.rest().starts_with(expected) {
            self.pos += expected.len_utf8();
            Ok(())
        } else {
            Err(self.err(self.pos, format!("expected '{expected}'")))
        }
    }

    pub(crate) fn try_consume_str(&mut self, lit: &str) -> bool {
        self.skip_ws();
        if self.rest().starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn try_consume_keyword(&mut self, kw: &str) -> bool {
        self.skip_ws();
        let rest = self.rest();
        if rest
            .as_bytes()
            .get(..kw.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(kw.as_bytes()))
        {
            let next = rest[kw.len()..].chars().next();
            if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_') {
                self.pos += kw.len();
                return true;
            }
        }
        false
    }

    fn parse_string(&mut self) -> Result<String, WorkshopParseError> {
        self.skip_ws();
        let start = self.pos;
        if !self.rest().starts_with('"') {
            return Err(self.err(start, "expected string literal"));
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(ch) = self.rest().chars().next() {
            self.pos += ch.len_utf8();
            match ch {
                '"' => return Ok(out),
                '\\' => {
                    let Some(esc) = self.rest().chars().next() else {
                        return Err(self.err(start, "unterminated string escape"));
                    };
                    self.pos += esc.len_utf8();
                    match esc {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
        Err(self.err(start, "unterminated string literal"))
    }

    fn parse_ident(&mut self) -> Result<String, WorkshopParseError> {
        self.skip_ws();
        let start = self.pos;
        let mut end = start;
        for ch in self.rest().chars() {
            if ch.is_alphanumeric() || ch == '_' {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        if end == start {
            return Err(self.err(start, "expected identifier"));
        }
        self.pos = end;
        Ok(self.src[start..end].to_owned())
    }

    fn parse_number(&mut self) -> Result<f64, WorkshopParseError> {
        self.skip_ws();
        let start = self.pos;
        let mut end = start;
        let mut seen_dot = false;
        for (idx, ch) in self.rest().char_indices() {
            if idx == 0 && ch == '-' {
                end += 1;
                continue;
            }
            if ch.is_ascii_digit() {
                end += ch.len_utf8();
            } else if ch == '.' && !seen_dot {
                seen_dot = true;
                end += 1;
            } else {
                break;
            }
        }
        let text = &self.src[start..end];
        let value = text
            .parse::<f64>()
            .map_err(|_| self.err(start, format!("invalid number '{text}'")))?;
        self.pos = end;
        Ok(value)
    }

    fn read_balanced_block(&mut self) -> Result<(usize, usize), WorkshopParseError> {
        self.consume_char('{')?;
        let open_pos = self.pos.saturating_sub(1);
        let start = self.pos;
        let mut depth = 1usize;
        let mut in_string = false;
        while depth > 0 {
            let rest = self.rest();
            if !in_string {
                if rest.starts_with("//") {
                    if let Some(nl) = rest.find('\n') {
                        self.pos += nl + 1;
                    } else {
                        self.pos = self.end;
                    }
                    continue;
                }
                if let Some(stripped) = rest.strip_prefix("/*") {
                    if let Some(close) = stripped.find("*/") {
                        self.pos += 2 + close + 2;
                    } else {
                        return Err(self.err(self.pos, "unterminated block comment"));
                    }
                    continue;
                }
            }
            let Some(ch) = rest.chars().next() else {
                break;
            };
            self.pos += ch.len_utf8();
            if in_string {
                if ch == '\\' {
                    if let Some(next) = self.rest().chars().next() {
                        self.pos += next.len_utf8();
                    }
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if depth != 0 {
            return Err(self.err(open_pos, "unterminated '{' block"));
        }
        Ok((start, self.pos - 1))
    }

    fn parse_program(&mut self) -> Result<WorkshopProgram, WorkshopParseError> {
        let mut program = WorkshopProgram::default();
        loop {
            self.skip_ws();
            if self.eof() {
                break;
            }
            if self.try_consume_keyword("settings") {
                let (s, e) = self.read_balanced_block()?;
                for line in self.src[s..e].lines() {
                    let trimmed = line.trim();
                    if let Some((k, v)) = trimmed.split_once(':') {
                        program
                            .settings
                            .push((k.trim().to_owned(), v.trim().to_owned()));
                    }
                }
                continue;
            }
            if self.try_consume_keyword("variables") {
                let (s, e) = self.read_balanced_block()?;
                parse_variables_block(&self.src[s..e], &mut program);
                continue;
            }
            if self.try_consume_keyword("subroutines") {
                let _ = self.read_balanced_block()?;
                continue;
            }
            let disabled = self.try_consume_keyword("disabled");
            if self.try_consume_keyword("rule") {
                let rule = self.parse_rule(disabled, &mut program.unknown_names)?;
                program.rules.push(rule);
                continue;
            }
            return Err(self.err(
                self.pos,
                format!(
                    "unexpected top-level token near '{}'",
                    self.rest().chars().take(24).collect::<String>()
                ),
            ));
        }
        Ok(program)
    }

    fn parse_rule(
        &mut self,
        disabled: bool,
        unknown_names: &mut BTreeMap<String, usize>,
    ) -> Result<WorkshopRule, WorkshopParseError> {
        self.consume_char('(')?;
        let name = self.parse_string()?;
        self.consume_char(')')?;
        self.consume_char('{')?;

        let mut event = WorkshopEventKind::OngoingGlobal;
        let mut team_filter = WorkshopTeamFilter::All;
        let mut hero_filter = None;
        let mut subroutine = None;
        let mut unknown_event = None;
        let mut conditions = Vec::new();
        let mut actions = Vec::new();

        loop {
            self.skip_ws();
            if self.try_consume_str("}") {
                break;
            }
            if self.eof() {
                return Err(self.err(self.pos, "unterminated rule block"));
            }
            if self.try_consume_keyword("event") {
                let (s, e) = self.read_balanced_block()?;
                let (ev, team, hero, unk_ev) = parse_event_block(self.src, s, e)?;
                event = ev;
                team_filter = team;
                hero_filter = hero;
                if ev == WorkshopEventKind::Subroutine {
                    subroutine = event_line(&self.src[s..e], 1).map(|l| l.to_ascii_lowercase());
                }
                unknown_event = unk_ev;
            } else if self.try_consume_keyword("conditions") {
                let (s, e) = self.read_balanced_block()?;
                conditions = parse_conditions_block(self.src, s, e)?;
            } else if self.try_consume_keyword("actions") {
                let (s, e) = self.read_balanced_block()?;
                actions = parse_actions_block(self.src, s, e)?;
            } else {
                return Err(self.err(self.pos, "expected 'event', 'conditions', or 'actions'"));
            }
        }

        let mut rule = WorkshopRule {
            name,
            disabled,
            disabled_reasons: Vec::new(),
            event,
            team_filter,
            hero_filter,
            subroutine,
            conditions,
            actions,
        };
        validate_rule(&mut rule, unknown_event, unknown_names);
        Ok(rule)
    }

    pub(crate) fn parse_expr(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        if self.depth == 0 {
            self.links = 0;
        }
        self.parse_choice()
    }

    fn parse_choice(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let condition = self.parse_or()?;
        if !self.try_consume_str("?") {
            return Ok(condition);
        }
        // `a ? b : c` is the client's own text for If-Then-Else.
        self.count_link()?;
        let then = self.parse_choice()?;
        self.consume_char(':')?;
        let otherwise = self.parse_choice()?;
        Ok(WorkshopExpr::Call {
            name: "if-then-else".into(),
            args: vec![condition, then, otherwise],
        })
    }

    fn parse_or(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut left = self.parse_and()?;
        while self.try_consume_str("||") {
            self.count_link()?;
            let right = self.parse_and()?;
            left = WorkshopExpr::Binary {
                op: WorkshopBinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut left = self.parse_cmp()?;
        while self.try_consume_str("&&") {
            self.count_link()?;
            let right = self.parse_cmp()?;
            left = WorkshopExpr::Binary {
                op: WorkshopBinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut left = self.parse_add()?;
        loop {
            let op = if self.try_consume_str("==") {
                WorkshopBinOp::Eq
            } else if self.try_consume_str("!=") {
                WorkshopBinOp::Ne
            } else if self.try_consume_str("<=") {
                WorkshopBinOp::Le
            } else if self.try_consume_str(">=") {
                WorkshopBinOp::Ge
            } else if self.try_consume_str("<") {
                WorkshopBinOp::Lt
            } else if self.try_consume_str(">") {
                WorkshopBinOp::Gt
            } else {
                break;
            };
            self.count_link()?;
            let right = self.parse_add()?;
            left = WorkshopExpr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = if self.try_consume_str("+") {
                WorkshopBinOp::Add
            } else if self.try_consume_str("-") {
                WorkshopBinOp::Sub
            } else {
                break;
            };
            self.count_link()?;
            let right = self.parse_mul()?;
            left = WorkshopExpr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = if self.try_consume_str("*") {
                WorkshopBinOp::Mul
            } else if self.try_consume_str("/") {
                WorkshopBinOp::Div
            } else if self.try_consume_str("%") {
                WorkshopBinOp::Mod
            } else {
                break;
            };
            self.count_link()?;
            let right = self.parse_unary()?;
            left = WorkshopExpr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    /// Every level of an expression costs stack here and again when the rule runs.
    fn parse_unary(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        if self.depth >= MAX_EXPR_DEPTH {
            return Err(self.err(self.pos, "expression is nested too deeply"));
        }
        self.depth += 1;
        let expr = self.parse_operand();
        self.depth -= 1;
        expr
    }

    fn count_link(&mut self) -> Result<(), WorkshopParseError> {
        self.links += 1;
        if self.links > MAX_EXPR_LINKS {
            return Err(self.err(self.pos, "expression is too long"));
        }
        Ok(())
    }

    fn parse_operand(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        if self.try_consume_str("!") {
            let expr = self.parse_unary()?;
            return Ok(WorkshopExpr::Unary {
                op: WorkshopUnaryOp::Not,
                expr: Box::new(expr),
            });
        }
        if self.try_consume_str("-") {
            let expr = self.parse_unary()?;
            return Ok(WorkshopExpr::Unary {
                op: WorkshopUnaryOp::Neg,
                expr: Box::new(expr),
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.try_consume_str(".") {
                self.count_link()?;
                let field = self.parse_ident()?;
                expr = WorkshopExpr::PlayerVar {
                    target: Box::new(expr),
                    name: field,
                };
            } else if self.try_consume_str("[") {
                self.count_link()?;
                let idx = self.parse_expr()?;
                self.consume_char(']')?;
                expr = WorkshopExpr::Call {
                    name: String::from("value in array"),
                    args: vec![expr, idx],
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let Some(ch) = self.peek_char() else {
            return Err(self.err(self.pos, "unexpected end of expression"));
        };
        if ch == '(' {
            self.consume_char('(')?;
            let inner = self.parse_expr()?;
            self.consume_char(')')?;
            return Ok(inner);
        }
        if ch == '"' {
            return Ok(WorkshopExpr::String(self.parse_string()?));
        }
        if ch.is_ascii_digit() {
            return Ok(WorkshopExpr::Number(self.parse_number()?));
        }

        let name_pos = self.pos;
        let name = self.parse_workshop_name()?;
        let lower = name.to_ascii_lowercase();

        if lower == "global" && self.try_consume_str(".") {
            let var = self.parse_ident()?;
            return Ok(WorkshopExpr::GlobalVar(var));
        }

        if self.try_consume_str("(") {
            if lower == "hero" {
                let label = self.parse_raw_paren_label()?;
                return Ok(WorkshopExpr::Hero(label));
            }
            if lower == "compare" {
                return self.parse_compare();
            }
            // Names such as "Route 66", "King's Row" and "Watchpoint: Gibraltar".
            if matches!(lower.as_str(), "map" | "game mode") {
                let label = self.parse_raw_paren_label()?;
                return Ok(WorkshopExpr::Call {
                    name: lower,
                    args: vec![WorkshopExpr::String(label)],
                });
            }
            let args = self.parse_arg_list()?;
            return match lower.as_str() {
                "vector" => {
                    if args.len() != 3 {
                        return Err(self.err(name_pos, "Vector expects 3 arguments"));
                    }
                    let mut it = args.into_iter();
                    Ok(WorkshopExpr::Vector {
                        x: Box::new(next_arg(&mut it, self.src, name_pos)?),
                        y: Box::new(next_arg(&mut it, self.src, name_pos)?),
                        z: Box::new(next_arg(&mut it, self.src, name_pos)?),
                    })
                }
                "button" => {
                    let arg = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| self.err(name_pos, "Button expects 1 argument"))?;
                    Ok(WorkshopExpr::Button(expr_as_label(&arg)))
                }
                "global variable" => {
                    let arg = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| self.err(name_pos, "Global Variable expects 1 argument"))?;
                    Ok(WorkshopExpr::GlobalVar(expr_as_label(&arg)))
                }
                "player variable" => {
                    if args.len() != 2 {
                        return Err(self.err(name_pos, "Player Variable expects 2 arguments"));
                    }
                    let mut it = args.into_iter();
                    let target = next_arg(&mut it, self.src, name_pos)?;
                    let var = next_arg(&mut it, self.src, name_pos)?;
                    Ok(WorkshopExpr::PlayerVar {
                        target: Box::new(target),
                        name: expr_as_label(&var),
                    })
                }
                "and" if args.len() == 2 => {
                    let mut it = args.into_iter();
                    Ok(WorkshopExpr::Binary {
                        op: WorkshopBinOp::And,
                        left: Box::new(next_arg(&mut it, self.src, name_pos)?),
                        right: Box::new(next_arg(&mut it, self.src, name_pos)?),
                    })
                }
                "or" if args.len() == 2 => {
                    let mut it = args.into_iter();
                    Ok(WorkshopExpr::Binary {
                        op: WorkshopBinOp::Or,
                        left: Box::new(next_arg(&mut it, self.src, name_pos)?),
                        right: Box::new(next_arg(&mut it, self.src, name_pos)?),
                    })
                }
                "not" if args.len() == 1 => {
                    let mut it = args.into_iter();
                    Ok(WorkshopExpr::Unary {
                        op: WorkshopUnaryOp::Not,
                        expr: Box::new(next_arg(&mut it, self.src, name_pos)?),
                    })
                }
                _ => Ok(WorkshopExpr::Call { name: lower, args }),
            };
        }

        match lower.as_str() {
            "true" => Ok(WorkshopExpr::Bool(true)),
            "false" => Ok(WorkshopExpr::Bool(false)),
            "null" => Ok(WorkshopExpr::Null),
            "event player" => Ok(WorkshopExpr::EventPlayer),
            "attacker" => Ok(WorkshopExpr::Attacker),
            "victim" => Ok(WorkshopExpr::Victim),
            "healer" => Ok(WorkshopExpr::Healer),
            "event damage" => Ok(WorkshopExpr::EventDamage),
            "empty array" => Ok(WorkshopExpr::EmptyArray),
            "current array element" => Ok(WorkshopExpr::CurrentArrayElement),
            "current array index" => Ok(WorkshopExpr::CurrentArrayIndex),
            "last text id" => Ok(WorkshopExpr::LastTextId),
            _ => Ok(WorkshopExpr::Ident(name)),
        }
    }

    pub(crate) fn parse_workshop_name(&mut self) -> Result<String, WorkshopParseError> {
        self.skip_ws();
        let start = self.pos;
        let first = self.parse_ident()?;
        let mut parts = vec![first];
        loop {
            // Allow hyphenated OW1 Workshop words like "Built-In" or "In-World" with no spaces.
            if self.rest().starts_with('-')
                && self.rest()[1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && parts.last().is_some_and(|w| {
                    HYPHEN_PREFIXES.iter().any(|prefix| {
                        w.rsplit('-')
                            .next()
                            .is_some_and(|part| part.eq_ignore_ascii_case(prefix))
                    })
                })
            {
                self.pos += 1;
                let suffix = self.parse_ident()?;
                if let Some(last) = parts.last_mut() {
                    last.push('-');
                    last.push_str(&suffix);
                }
                continue;
            }
            let saved = self.pos;
            self.skip_ws();
            let Some(next_ch) = self.rest().chars().next() else {
                self.pos = saved;
                break;
            };
            let allow_slot_digit = matches!(next_ch, '1' | '2')
                && parts.last().is_some_and(|w| {
                    w.eq_ignore_ascii_case("team") || w.eq_ignore_ascii_case("ability")
                })
                && self.rest()[1..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            if !next_ch.is_alphabetic() && !allow_slot_digit {
                self.pos = saved;
                break;
            }
            let word = self.parse_ident()?;
            parts.push(word);
        }
        if parts.is_empty() {
            return Err(self.err(start, "expected workshop identifier"));
        }
        Ok(parts.join(" "))
    }

    /// `Compare(left, ==, right)`, the function form of a comparison.
    fn parse_compare(&mut self) -> Result<WorkshopExpr, WorkshopParseError> {
        let left = self.parse_expr()?;
        self.consume_char(',')?;
        let op = [
            ("==", WorkshopBinOp::Eq),
            ("!=", WorkshopBinOp::Ne),
            ("<=", WorkshopBinOp::Le),
            (">=", WorkshopBinOp::Ge),
            ("<", WorkshopBinOp::Lt),
            (">", WorkshopBinOp::Gt),
        ]
        .into_iter()
        .find_map(|(text, op)| self.try_consume_str(text).then_some(op))
        .ok_or_else(|| self.err(self.pos, "Compare expects a comparison operator"))?;
        self.consume_char(',')?;
        let right = self.parse_expr()?;
        self.consume_char(')')?;
        Ok(WorkshopExpr::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn parse_raw_paren_label(&mut self) -> Result<String, WorkshopParseError> {
        self.skip_ws();
        let start = self.pos;
        if self.rest().starts_with('"') {
            let label = self.parse_string()?;
            self.consume_char(')')?;
            return Ok(label);
        }
        let mut depth = 1usize;
        while depth > 0 {
            let Some(ch) = self.rest().chars().next() else {
                return Err(self.err(start, "unterminated '(' in Hero label"));
            };
            self.pos += ch.len_utf8();
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
        }
        let label = self.src[start..self.pos - 1].trim();
        if label.is_empty() {
            return Err(self.err(start, "Hero expects 1 argument"));
        }
        Ok(label.to_owned())
    }

    pub(crate) fn parse_arg_list(&mut self) -> Result<Vec<WorkshopExpr>, WorkshopParseError> {
        let mut args = Vec::new();
        if self.try_consume_str(")") {
            return Ok(args);
        }
        loop {
            args.push(self.parse_expr()?);
            if self.try_consume_str(",") {
                continue;
            }
            self.consume_char(')')?;
            break;
        }
        Ok(args)
    }
}

pub(crate) fn expr_as_label(expr: &WorkshopExpr) -> String {
    match expr {
        WorkshopExpr::String(s)
        | WorkshopExpr::Ident(s)
        | WorkshopExpr::Button(s)
        | WorkshopExpr::Hero(s) => s.clone(),
        WorkshopExpr::GlobalVar(v) => v.clone(),
        WorkshopExpr::Number(n) => n.to_string(),
        other => format!("{other:?}"),
    }
}

pub(crate) fn next_arg(
    it: &mut std::vec::IntoIter<WorkshopExpr>,
    src: &str,
    pos: usize,
) -> Result<WorkshopExpr, WorkshopParseError> {
    it.next()
        .ok_or_else(|| syntax_err(src, pos, "missing workshop argument"))
}

fn parse_variables_block(raw: &str, program: &mut WorkshopProgram) {
    let mut in_player = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("global:") {
            in_player = false;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("player:") {
            in_player = true;
            continue;
        }
        if let Some((idx_str, name_str)) = trimmed.split_once(':') {
            if let Ok(idx) = idx_str.trim().parse::<u16>() {
                let name = name_str.trim().trim_end_matches(';').to_owned();
                if in_player {
                    program.player_vars.push((idx, name));
                } else {
                    program.global_vars.push((idx, name));
                }
            }
        }
    }
}

/// The `index`-th line of an event block, without its semicolon.
fn event_line(raw: &str, index: usize) -> Option<&str> {
    raw.lines()
        .map(|l| {
            l.split("//")
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(';')
        })
        .filter(|l| !l.is_empty())
        .nth(index)
}

fn parse_event_block(
    src: &str,
    start: usize,
    end: usize,
) -> Result<
    (
        WorkshopEventKind,
        WorkshopTeamFilter,
        Option<String>,
        Option<String>,
    ),
    WorkshopParseError,
> {
    let raw = &src[start..end];
    let lines: Vec<&str> = (0..3).map_while(|i| event_line(raw, i)).collect();
    let Some(first_raw) = lines.first() else {
        return Err(syntax_err(src, start, "empty event block"));
    };
    let first = first_raw.to_ascii_lowercase();
    let (kind, unknown_event) = match first.as_str() {
        "ongoing - global" => (WorkshopEventKind::OngoingGlobal, None),
        "ongoing - each player" => (WorkshopEventKind::OngoingEachPlayer, None),
        "player dealt damage" => (WorkshopEventKind::PlayerDealtDamage, None),
        "player took damage" => (WorkshopEventKind::PlayerTookDamage, None),
        "player earned elimination" => (WorkshopEventKind::PlayerEarnedElimination, None),
        "player joined match" => (WorkshopEventKind::PlayerJoinedMatch, None),
        "player died" => (WorkshopEventKind::PlayerDied, None),
        "player dealt final blow" => (WorkshopEventKind::PlayerDealtFinalBlow, None),
        "player dealt healing" => (WorkshopEventKind::PlayerDealtHealing, None),
        "player received healing" => (WorkshopEventKind::PlayerReceivedHealing, None),
        "player left match" => (WorkshopEventKind::PlayerLeftMatch, None),
        "subroutine" => (WorkshopEventKind::Subroutine, None),
        other => (WorkshopEventKind::OngoingGlobal, Some(other.to_owned())),
    };
    let team = match lines.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("team 1") => WorkshopTeamFilter::Team1,
        Some("team 2") => WorkshopTeamFilter::Team2,
        _ => WorkshopTeamFilter::All,
    };
    let hero = lines.get(2).and_then(|h| {
        if h.eq_ignore_ascii_case("all") {
            None
        } else {
            Some((*h).to_owned())
        }
    });
    Ok((kind, team, hero, unknown_event))
}

fn split_statement_spans(
    src: &str,
    start: usize,
    end: usize,
) -> Result<Vec<(usize, usize)>, WorkshopParseError> {
    let mut out = Vec::new();
    let mut i = start;
    let mut stmt_start: Option<usize> = None;
    let mut in_string = false;
    let mut string_start = start;
    let mut paren_depth = 0usize;
    let mut open_paren_pos = start;

    while i < end {
        let rest = &src[i..end];
        if !in_string {
            if rest.starts_with("//") {
                if let Some(nl) = rest.find('\n') {
                    i += nl + 1;
                } else {
                    i = end;
                }
                continue;
            }
            if let Some(stripped) = rest.strip_prefix("/*") {
                if let Some(close) = stripped.find("*/") {
                    i += 2 + close + 2;
                    continue;
                }
                return Err(syntax_err(src, i, "unterminated block comment"));
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        let next_i = i + ch.len_utf8();
        if in_string {
            if ch == '\\' {
                if let Some(esc) = src[next_i..end].chars().next() {
                    i = next_i + esc.len_utf8();
                } else {
                    return Err(syntax_err(src, string_start, "unterminated string escape"));
                }
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            i = next_i;
            continue;
        }
        if ch == '"' {
            if stmt_start.is_none() {
                stmt_start = Some(i);
            }
            in_string = true;
            string_start = i;
            i = next_i;
            continue;
        }
        match ch {
            '(' => {
                if stmt_start.is_none() {
                    stmt_start = Some(i);
                }
                if paren_depth == 0 {
                    open_paren_pos = i;
                }
                paren_depth += 1;
            }
            ')' => {
                if paren_depth == 0 {
                    return Err(syntax_err(src, i, "unexpected ')'"));
                }
                paren_depth -= 1;
            }
            ';' if paren_depth == 0 => {
                if let Some(s) = stmt_start.take() {
                    if !src[s..i].trim().is_empty() {
                        out.push((s, i));
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                if stmt_start.is_none() {
                    stmt_start = Some(i);
                }
            }
        }
        i = next_i;
    }

    if in_string {
        return Err(syntax_err(src, string_start, "unterminated string literal"));
    }
    if paren_depth != 0 {
        return Err(syntax_err(src, open_paren_pos, "unterminated '('"));
    }
    if let Some(s) = stmt_start {
        if !src[s..end].trim().is_empty() {
            out.push((s, end));
        }
    }
    Ok(out)
}

fn strip_disabled_prefix(src: &str, start: usize, end: usize) -> Option<usize> {
    let slice = &src[start..end];
    let kw = "disabled";
    if slice.len() > kw.len()
        && slice
            .as_bytes()
            .get(..kw.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(kw.as_bytes()))
    {
        let rest = &slice[kw.len()..];
        let first = rest.chars().next()?;
        if first.is_whitespace() {
            let trimmed_start = start + kw.len() + (rest.len() - rest.trim_start().len());
            let next_ch = src[trimmed_start..end].chars().next()?;
            if !matches!(next_ch, '(' | '=' | '.') {
                return Some(trimmed_start);
            }
        }
    }
    None
}

/// The game writes a comment as a string in front of its action or condition.
fn skip_comment(src: &str, start: usize, end: usize) -> usize {
    let mut parser = Parser::new_slice(src, start, end);
    parser.skip_ws();
    if !parser.rest().starts_with('"') || parser.parse_string().is_err() {
        return start;
    }
    match parser.peek_char() {
        Some(next) if next.is_alphabetic() => parser.pos,
        _ => start,
    }
}

fn parse_conditions_block(
    src: &str,
    start: usize,
    end: usize,
) -> Result<Vec<WorkshopExpr>, WorkshopParseError> {
    let mut conditions = Vec::new();
    for (s, e) in split_statement_spans(src, start, end)? {
        let s = skip_comment(src, s, e);
        if let Some(inner_start) = strip_disabled_prefix(src, s, e) {
            let mut parser = Parser::new_slice(src, inner_start, e);
            let _ = parser.parse_expr()?;
            parser.skip_ws();
            if !parser.eof() {
                return Err(syntax_err(
                    src,
                    parser.pos(),
                    "unexpected trailing tokens in condition",
                ));
            }
            continue;
        }
        let mut parser = Parser::new_slice(src, s, e);
        conditions.push(parser.parse_expr()?);
        parser.skip_ws();
        if !parser.eof() {
            return Err(syntax_err(
                src,
                parser.pos(),
                "unexpected trailing tokens in condition",
            ));
        }
    }
    Ok(conditions)
}

fn parse_actions_block(
    src: &str,
    start: usize,
    end: usize,
) -> Result<Vec<WorkshopAction>, WorkshopParseError> {
    let mut actions = Vec::new();
    for (s, e) in split_statement_spans(src, start, end)? {
        let s = skip_comment(src, s, e);
        if let Some(inner_start) = strip_disabled_prefix(src, s, e) {
            let _ = parse_action_stmt(src, inner_start, e)?;
            continue;
        }
        actions.push(parse_action_stmt(src, s, e)?);
    }
    Ok(actions)
}
