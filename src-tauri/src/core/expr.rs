//! Simple arithmetic expression evaluator for draft cells.
//! Supports digits, decimal points, `+ - * / ( )`, and whitespace.
//! Operator precedence: `*` `/` before `+` `-`. Letters and other chars → None.

/// Evaluate a simple arithmetic expression.
/// Returns a display string on success, or `None` for invalid / unsafe input.
pub fn eval_simple_expr(input: &str) -> Option<String> {
    let chars: Vec<char> = input.chars().collect();
    if chars.iter().all(|c| c.is_whitespace()) {
        return None;
    }
    // Reject letters and any char outside the safe set (digits, ops, parens, space, decimal).
    for c in &chars {
        if c.is_alphabetic() {
            return None;
        }
        if !(c.is_ascii_digit()
            || c.is_whitespace()
            || matches!(c, '+' | '-' | '*' | '/' | '(' | ')' | '.'))
        {
            return None;
        }
    }

    let mut p = Parser {
        chars: &chars,
        i: 0,
    };
    let value = p.parse_expr()?;
    p.skip_ws();
    if p.i != chars.len() {
        return None;
    }
    if !value.is_finite() {
        return None;
    }
    Some(format_number(value))
}

fn format_number(n: f64) -> String {
    // Prefer integer form when the value is (nearly) integral.
    if n.fract().abs() < 1e-12 && n.abs() < (i64::MAX as f64) {
        format!("{}", n.round() as i64)
    } else {
        // Trim redundant trailing zeros from default formatting.
        let s = format!("{n}");
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    }
}

struct Parser<'a> {
    chars: &'a [char],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.chars.len() && self.chars[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.chars.get(self.i).copied()
    }

    fn bump(&mut self) -> Option<char> {
        self.skip_ws();
        let c = self.chars.get(self.i).copied()?;
        self.i += 1;
        Some(c)
    }

    /// expr = term (('+' | '-') term)*
    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.bump();
                    left += self.parse_term()?;
                }
                Some('-') => {
                    self.bump();
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    /// term = unary (('*' | '/') unary)*
    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.bump();
                    left *= self.parse_unary()?;
                }
                Some('/') => {
                    self.bump();
                    let right = self.parse_unary()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                _ => break,
            }
        }
        Some(left)
    }

    /// unary = '-' unary | primary
    fn parse_unary(&mut self) -> Option<f64> {
        if self.peek() == Some('-') {
            self.bump();
            return Some(-self.parse_unary()?);
        }
        if self.peek() == Some('+') {
            self.bump();
            return self.parse_unary();
        }
        self.parse_primary()
    }

    /// primary = number | '(' expr ')'
    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek() {
            Some('(') => {
                self.bump();
                let v = self.parse_expr()?;
                if self.bump() != Some(')') {
                    return None;
                }
                Some(v)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => self.parse_number(),
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.i;
        let mut saw_digit = false;
        let mut saw_dot = false;
        while self.i < self.chars.len() {
            let c = self.chars[self.i];
            if c.is_ascii_digit() {
                saw_digit = true;
                self.i += 1;
            } else if c == '.' && !saw_dot {
                saw_dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if !saw_digit {
            return None;
        }
        let s: String = self.chars[start..self.i].iter().collect();
        s.parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_basic() {
        // Precedence: * / before + -
        assert_eq!(eval_simple_expr("1+2*3").as_deref(), Some("7"));
    }

    #[test]
    fn eval_rejects_letters() {
        assert!(eval_simple_expr("1+abc").is_none());
    }

    #[test]
    fn eval_parens_and_div() {
        assert_eq!(eval_simple_expr("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(eval_simple_expr("1/2").as_deref(), Some("0.5"));
        assert_eq!(eval_simple_expr(" 10 - 4 / 2 ").as_deref(), Some("8"));
    }

    #[test]
    fn eval_unary_and_div_zero() {
        assert_eq!(eval_simple_expr("-1+2").as_deref(), Some("1"));
        assert!(eval_simple_expr("1/0").is_none());
        assert!(eval_simple_expr("").is_none());
        assert!(eval_simple_expr("   ").is_none());
    }
}
