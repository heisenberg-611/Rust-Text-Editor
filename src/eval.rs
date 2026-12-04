//! Lightweight recursive-descent math expression evaluator
//! Supports: +, -, *, /, %, ^, parentheses, integers, and floats.

pub fn evaluate_expression(expr: &str) -> Option<f64> {
    let clean = expr.trim();
    if clean.is_empty() {
        return None;
    }
    let tokens = tokenize(clean)?;
    let mut parser = Parser { tokens, pos: 0 };
    let result = parser.parse_expression()?;
    if parser.pos == parser.tokens.len() && result.is_finite() {
        Some(result)
    } else {
        None
    }
}

pub fn format_math_value(val: f64) -> String {
    if !val.is_finite() {
        return String::new();
    }
    if val.fract() == 0.0 && val >= i64::MIN as f64 && val <= i64::MAX as f64 {
        format!("{}", val as i64)
    } else {
        let s = format!("{:.4}", val);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

pub fn find_math_trigger(line: &str) -> Option<(&str, f64)> {
    let triggers = ["//=", "//!=", "//! ", "//#=", "//# ", "#="];
    for trigger in triggers {
        if let Some(idx) = line.find(trigger) {
            let expr_part = &line[idx + trigger.len()..];
            if let Some(eq_idx) = expr_part.rfind('=') {
                let lhs = &expr_part[..eq_idx];
                let rhs = &expr_part[eq_idx + 1..];
                if let (Some(lhs_val), Ok(rhs_val)) =
                    (evaluate_expression(lhs), rhs.trim().parse::<f64>())
                    && (lhs_val - rhs_val).abs() < 1e-6
                {
                    // Result was already committed after '='
                    return None;
                }
                if let Some(val) = evaluate_expression(rhs) {
                    return Some((trigger, val));
                }
            } else if let Some(val) = evaluate_expression(expr_part) {
                return Some((trigger, val));
            }
        }
    }
    None
}

#[derive(Debug, PartialEq, Clone)]
enum Token {
    Number(f64),
    Plus,
    Minus,
    Multiply,
    Divide,
    Modulo,
    Power,
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }

        match c {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Multiply);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Divide);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Modulo);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Power);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                let mut has_dot = c == '.';
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || (!has_dot && chars[i] == '.'))
                {
                    if chars[i] == '.' {
                        has_dot = true;
                    }
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                let num = num_str.parse::<f64>().ok()?;
                tokens.push(Token::Number(num));
            }
            _ => {
                return None;
            }
        }
    }

    Some(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn parse_expression(&mut self) -> Option<f64> {
        self.parse_additive()
    }

    fn parse_additive(&mut self) -> Option<f64> {
        let mut left = self.parse_multiplicative()?;

        while self.pos < self.tokens.len() {
            match self.tokens[self.pos] {
                Token::Plus => {
                    self.pos += 1;
                    let right = self.parse_multiplicative()?;
                    left += right;
                }
                Token::Minus => {
                    self.pos += 1;
                    let right = self.parse_multiplicative()?;
                    left -= right;
                }
                _ => break,
            }
        }

        Some(left)
    }

    fn parse_multiplicative(&mut self) -> Option<f64> {
        let mut left = self.parse_power()?;

        while self.pos < self.tokens.len() {
            match self.tokens[self.pos] {
                Token::Multiply => {
                    self.pos += 1;
                    let right = self.parse_power()?;
                    left *= right;
                }
                Token::Divide => {
                    self.pos += 1;
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                Token::Modulo => {
                    self.pos += 1;
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return None;
                    }
                    left %= right;
                }
                _ => break,
            }
        }

        Some(left)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let left = self.parse_unary()?;

        if self.pos < self.tokens.len() && self.tokens[self.pos] == Token::Power {
            self.pos += 1;
            let right = self.parse_power()?; // Right associative
            Some(left.powf(right))
        } else {
            Some(left)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        if self.pos < self.tokens.len() {
            if self.tokens[self.pos] == Token::Minus {
                self.pos += 1;
                let val = self.parse_unary()?;
                return Some(-val);
            } else if self.tokens[self.pos] == Token::Plus {
                self.pos += 1;
                return self.parse_unary();
            }
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.pos >= self.tokens.len() {
            return None;
        }

        match self.tokens[self.pos] {
            Token::Number(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::LParen => {
                self.pos += 1;
                let expr = self.parse_expression()?;
                if self.pos < self.tokens.len() && self.tokens[self.pos] == Token::RParen {
                    self.pos += 1;
                    Some(expr)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_arithmetic() {
        assert_eq!(evaluate_expression("2 + 2"), Some(4.0));
        assert_eq!(evaluate_expression("10 - 3 * 2"), Some(4.0));
        assert_eq!(evaluate_expression("(10 - 3) * 2"), Some(14.0));
        assert_eq!(evaluate_expression("100 / 4 / 5"), Some(5.0));
        assert_eq!(evaluate_expression("2 ^ 10"), Some(1024.0));
        assert_eq!(evaluate_expression("10 % 3"), Some(1.0));
    }

    #[test]
    fn test_triggers() {
        let line1 = "let buffer_size = 1024; //= 1024 * 768";
        assert_eq!(find_math_trigger(line1), Some(("//=", 786432.0)));

        let line2 = "# Total: //! (50 + 25) * 4";
        assert_eq!(find_math_trigger(line2), Some(("//! ", 300.0)));

        // Already committed result should not trigger duplicate append
        let committed = "//= 1024 * 768 = 786432";
        assert_eq!(find_math_trigger(committed), None);
    }

    #[test]
    fn test_format_math_value_no_trailing_dot() {
        assert_eq!(format_math_value(10.00001), "10");
        assert_eq!(format_math_value(3.5), "3.5");
        assert_eq!(format_math_value(42.0), "42");
    }
}
