use std::f64::consts::{E, PI, TAU};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcResult {
    pub expression: String,
    pub value_str: String,
    pub alt_hint: Option<String>,
}

/// Evaluates an expression typed directly into the App Launcher filter box.
///
/// - Leading `=` evaluates any valid expression (including constants like `=pi` or `=0xff`).
/// - Without `=`, only triggers if the query looks like a calculation (contains an operator,
///   parentheses, function call, `%`, `0x`, or `0b`) so normal app searches aren't polluted.
pub fn evaluate_launcher_expr(query: &str) -> Option<CalcResult> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (expr, explicit) = if let Some(rest) = trimmed.strip_prefix('=') {
        (rest.trim(), true)
    } else {
        (trimmed, false)
    };

    if expr.is_empty() {
        return None;
    }

    if !explicit && !looks_like_calculation(expr) {
        return None;
    }

    evaluate_explicit(expr).ok()
}

/// Evaluates an explicit math expression (e.g. from `:calc <expr>` or `=<expr>`).
pub fn evaluate_explicit(expr: &str) -> Result<CalcResult, String> {
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return Err("Empty expression".to_string());
    }

    let mut parser = Parser::new(&tokens);
    let value = parser.parse_expr()?;
    if parser.pos < parser.tokens.len() {
        return Err("Unexpected trailing token".to_string());
    }
    if !value.is_finite() {
        return Err("Result is undefined or infinite".to_string());
    }

    let value_str = format_number(value);
    let alt_hint = format_alt_hint(value);

    Ok(CalcResult {
        expression: expr.trim().to_string(),
        value_str,
        alt_hint,
    })
}

fn looks_like_calculation(s: &str) -> bool {
    let lower = s.to_lowercase();
    if lower.starts_with("0x") || lower.starts_with("0b") {
        return true;
    }
    let has_digit = s.chars().any(|c| c.is_ascii_digit());
    let has_op = s
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')'));
    if has_digit && has_op {
        return true;
    }
    if s.contains('(') && s.contains(')') {
        return true;
    }
    false
}

fn format_number(v: f64) -> String {
    // Eliminate negative zero and tiny IEEE-754 representation artifacts (e.g. 0.1 + 0.2)
    let cleaned = if v.abs() < 1e-12 { 0.0 } else { v };

    if cleaned.abs() < 1e15 && (cleaned - cleaned.round()).abs() < 1e-10 {
        return format!("{}", cleaned.round() as i64);
    }

    // Round to 12 significant digits to clean up 0.30000000000000004 -> 0.3
    let abs = cleaned.abs();
    if abs > 0.0 && (abs >= 1e12 || abs < 1e-6) {
        let s = format!("{cleaned:.10e}");
        return s;
    }

    let digits = if abs >= 1.0 {
        let int_digits = abs.log10().floor() as i32 + 1;
        (12 - int_digits).clamp(0, 10) as usize
    } else {
        10
    };
    let factor = 10_f64.powi(digits as i32);
    let rounded = (cleaned * factor).round() / factor;
    let formatted = format!("{rounded:.digits$}");
    if formatted.contains('.') {
        formatted
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        formatted
    }
}

fn format_alt_hint(v: f64) -> Option<String> {
    if v.abs() < 1e15 && (v - v.round()).abs() < 1e-10 {
        let n = v.round() as i64;
        if (0..=0xFFFF_FFFF).contains(&n) {
            return Some(format!("0x{n:X}"));
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '_' {
            i += 1;
            continue;
        }

        // Hex literal: 0x...
        if c == '0' && i + 1 < chars.len() && matches!(chars[i + 1], 'x' | 'X') {
            i += 2;
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_hexdigit() || chars[i] == '_') {
                i += 1;
            }
            let hex: String = chars[start..i].iter().filter(|&&ch| ch != '_').collect();
            let val = u64::from_str_radix(&hex, 16)
                .map_err(|_| format!("Invalid hex literal `0x{hex}`"))?;
            out.push(Token::Number(val as f64));
            continue;
        }

        // Binary literal: 0b...
        if c == '0' && i + 1 < chars.len() && matches!(chars[i + 1], 'b' | 'B') {
            i += 2;
            let start = i;
            while i < chars.len() && matches!(chars[i], '0' | '1' | '_') {
                i += 1;
            }
            let bin: String = chars[start..i].iter().filter(|&&ch| ch != '_').collect();
            let val = u64::from_str_radix(&bin, 2)
                .map_err(|_| format!("Invalid binary literal `0b{bin}`"))?;
            out.push(Token::Number(val as f64));
            continue;
        }

        // Decimal / scientific number
        if c.is_ascii_digit() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = i;
            let mut has_dot = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch.is_ascii_digit() || ch == '_' {
                    i += 1;
                } else if ch == '.' && !has_dot {
                    has_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            // Optional scientific exponent: e.g. 1e6, 2.5e-3
            if i < chars.len() && matches!(chars[i], 'e' | 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && matches!(chars[i], '+' | '-') {
                    i += 1;
                }
                let exp_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i == exp_start {
                    i = save;
                }
            }
            let num_str: String = chars[start..i].iter().filter(|&&ch| ch != '_').collect();
            let val = num_str
                .parse::<f64>()
                .map_err(|_| format!("Invalid number `{num_str}`"))?;
            out.push(Token::Number(val));
            continue;
        }

        // Identifier (function or constant)
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            out.push(Token::Ident(ident.to_lowercase()));
            continue;
        }

        let tok = match c {
            '+' => Token::Plus,
            '-' | '−' => Token::Minus,
            '*' | '×' => Token::Star,
            '/' | '÷' => Token::Slash,
            '%' => Token::Percent,
            '^' => Token::Caret,
            '(' => Token::LParen,
            ')' => Token::RParen,
            ',' => Token::Comma,
            _ => return Err(format!("Unexpected character `{c}`")),
        };
        out.push(tok);
        i += 1;
    }

    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos)?.clone();
        self.pos += 1;
        Some(tok)
    }

    // expr := term (('+' | '-') term)*
    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut left = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.next();
                    left += self.parse_term()?;
                }
                Token::Minus => {
                    self.next();
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    // term := power (('*' | '/' | '%' | implicit '*') power)*
    fn parse_term(&mut self) -> Result<f64, String> {
        let mut left = self.parse_power()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.next();
                    left *= self.parse_power()?;
                }
                Token::Slash => {
                    self.next();
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return Err("Division by zero".to_string());
                    }
                    left /= right;
                }
                Token::Percent => {
                    self.next();
                    // Binary modulo if followed by an operand; otherwise postfix percent (/100)
                    if matches!(
                        self.peek(),
                        Some(Token::Number(_) | Token::Ident(_) | Token::LParen)
                    ) {
                        let right = self.parse_power()?;
                        if right == 0.0 {
                            return Err("Modulo by zero".to_string());
                        }
                        left %= right;
                    } else {
                        left /= 100.0;
                    }
                }
                // Implicit multiplication: `2(3+4)` or `2pi`
                Token::LParen | Token::Ident(_) => {
                    left *= self.parse_power()?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    // power := unary ('^' power)?  (right-associative)
    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_power()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    // unary := ('+' | '-') unary | primary
    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.next();
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        match self.next() {
            Some(Token::Number(n)) => Ok(n),
            Some(Token::LParen) => {
                let val = self.parse_expr()?;
                match self.next() {
                    Some(Token::RParen) => Ok(val),
                    _ => Err("Missing closing parenthesis".to_string()),
                }
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.parse_expr()?);
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    match self.next() {
                        Some(Token::RParen) => eval_function(&name, &args),
                        _ => Err(format!("Missing `)` in `{name}(...)`")),
                    }
                } else {
                    eval_constant(&name)
                }
            }
            _ => Err("Expected number or expression".to_string()),
        }
    }
}

fn eval_constant(name: &str) -> Result<f64, String> {
    match name {
        "pi" => Ok(PI),
        "e" => Ok(E),
        "tau" => Ok(TAU),
        _ => Err(format!("Unknown identifier `{name}`")),
    }
}

fn eval_function(name: &str, args: &[f64]) -> Result<f64, String> {
    match (name, args) {
        ("sqrt", [x]) => Ok(x.sqrt()),
        ("cbrt", [x]) => Ok(x.cbrt()),
        ("abs", [x]) => Ok(x.abs()),
        ("sin", [x]) => Ok(x.sin()),
        ("cos", [x]) => Ok(x.cos()),
        ("tan", [x]) => Ok(x.tan()),
        ("asin", [x]) => Ok(x.asin()),
        ("acos", [x]) => Ok(x.acos()),
        ("atan", [x]) => Ok(x.atan()),
        ("ln", [x]) => Ok(x.ln()),
        ("log" | "log10", [x]) => Ok(x.log10()),
        ("log2", [x]) => Ok(x.log2()),
        ("exp", [x]) => Ok(x.exp()),
        ("floor", [x]) => Ok(x.floor()),
        ("ceil", [x]) => Ok(x.ceil()),
        ("round", [x]) => Ok(x.round()),
        ("deg", [x]) => Ok(x.to_degrees()),
        ("rad", [x]) => Ok(x.to_radians()),
        ("pow", [a, b]) => Ok(a.powf(*b)),
        ("min", [a, b]) => Ok(a.min(*b)),
        ("max", [a, b]) => Ok(a.max(*b)),
        _ => Err(format!(
            "Unknown function `{name}` with {} argument(s)",
            args.len()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_basic_and_scientific_math() {
        assert_eq!(evaluate_launcher_expr("2 + 2").unwrap().value_str, "4");
        assert_eq!(
            evaluate_launcher_expr("(15 * 4) / 3").unwrap().value_str,
            "20"
        );
        assert_eq!(evaluate_launcher_expr("2^10").unwrap().value_str, "1024");
        assert_eq!(
            evaluate_launcher_expr("0.1 + 0.2").unwrap().value_str,
            "0.3"
        );
        assert_eq!(
            evaluate_launcher_expr("sqrt(144) + 2(3+4)")
                .unwrap()
                .value_str,
            "26"
        );
        assert_eq!(
            evaluate_launcher_expr("sin(pi / 2)").unwrap().value_str,
            "1"
        );
        assert_eq!(evaluate_launcher_expr("0xff + 1").unwrap().value_str, "256");
        assert_eq!(
            evaluate_launcher_expr("0b1010 * 3").unwrap().value_str,
            "30"
        );
        assert_eq!(evaluate_launcher_expr("250 * 20%").unwrap().value_str, "50");
        assert_eq!(
            evaluate_launcher_expr("=pi").unwrap().value_str,
            "3.1415926536"
        );
    }

    #[test]
    fn ignores_ordinary_app_queries() {
        assert!(evaluate_launcher_expr("firefox").is_none());
        assert!(evaluate_launcher_expr("kitty").is_none());
        assert!(evaluate_launcher_expr("e").is_none());
        assert!(evaluate_launcher_expr("1password").is_none());
        assert!(evaluate_launcher_expr("42").is_none());
    }
}
