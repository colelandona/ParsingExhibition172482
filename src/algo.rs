//! The shunting-yard algorithm, expressed as a list of "events" that the
//! visualizer can replay forwards and backwards.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An operand goes straight to the output queue.
    Output,
    /// An operator or '(' is pushed onto the stack.
    Push,
    /// The top of the stack is popped to the output queue.
    Pop,
    /// A '(' is discarded together with the ')' that matched it.
    Match,
    /// Input exhausted and stack empty.
    Done,
}

#[derive(Debug, Clone)]
pub struct Event {
    pub kind: Kind,
    /// Index of the input token being read (None while flushing the stack).
    pub index: Option<usize>,
    /// Index of the token that moves (for Match: the '(' that is discarded).
    pub target: usize,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub enum ParseError {
    BadChar(char),
    Empty,
    Mismatched,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::BadChar(c) => write!(f, "Unsupported character '{c}'"),
            ParseError::Empty => write!(f, "Empty expression"),
            ParseError::Mismatched => write!(f, "Mismatched parentheses"),
        }
    }
}

pub fn prec(t: &str) -> Option<u8> {
    match t {
        "+" | "-" => Some(1),
        "*" | "/" => Some(2),
        "^" => Some(3),
        _ => None,
    }
}

pub fn is_right_assoc(t: &str) -> bool {
    t == "^"
}

pub fn tokenize(expr: &str) -> Result<Vec<String>, ParseError> {
    let chars: Vec<char> = expr.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else if "+-*/^()".contains(c) {
            tokens.push(c.to_string());
            i += 1;
        } else {
            return Err(ParseError::BadChar(c));
        }
    }
    if tokens.is_empty() {
        Err(ParseError::Empty)
    } else {
        Ok(tokens)
    }
}

pub fn build_events(tokens: &[String]) -> Result<Vec<Event>, ParseError> {
    let mut events = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut output: Vec<usize> = Vec::new();

    for (i, tok) in tokens.iter().enumerate() {
        let t = tok.as_str();
        if let Some(p) = prec(t) {
            while let Some(&top) = stack.last() {
                let tt = tokens[top].as_str();
                let Some(tp) = prec(tt) else { break }; // '(' stops popping
                let should_pop = tp > p || (tp == p && !is_right_assoc(t));
                if !should_pop {
                    break;
                }
                stack.pop();
                output.push(top);
                let why = if tp > p {
                    format!("'{tt}' has higher precedence than '{t}'")
                } else {
                    format!("'{tt}' ties with '{t}', which is left-associative")
                };
                events.push(Event {
                    kind: Kind::Pop,
                    index: Some(i),
                    target: top,
                    text: format!("{why}: pop '{tt}' to the output"),
                });
            }
            stack.push(i);
            events.push(Event {
                kind: Kind::Push,
                index: Some(i),
                target: i,
                text: format!("Push operator '{t}' onto the stack"),
            });
        } else if t == "(" {
            stack.push(i);
            events.push(Event {
                kind: Kind::Push,
                index: Some(i),
                target: i,
                text: "'(' always goes onto the stack".to_string(),
            });
        } else if t == ")" {
            loop {
                match stack.pop() {
                    None => return Err(ParseError::Mismatched),
                    Some(top) if tokens[top] == "(" => {
                        events.push(Event {
                            kind: Kind::Match,
                            index: Some(i),
                            target: top,
                            text: "Found the matching '(': discard the pair".to_string(),
                        });
                        break;
                    }
                    Some(top) => {
                        output.push(top);
                        events.push(Event {
                            kind: Kind::Pop,
                            index: Some(i),
                            target: top,
                            text: format!(
                                "')' seen: pop '{}' to the output until we reach '('",
                                tokens[top]
                            ),
                        });
                    }
                }
            }
        } else {
            output.push(i);
            events.push(Event {
                kind: Kind::Output,
                index: Some(i),
                target: i,
                text: format!("'{t}' is an operand: send it straight to the output"),
            });
        }
    }

    while let Some(top) = stack.pop() {
        if tokens[top] == "(" {
            return Err(ParseError::Mismatched);
        }
        output.push(top);
        events.push(Event {
            kind: Kind::Pop,
            index: None,
            target: top,
            text: format!(
                "Input exhausted: pop remaining operator '{}' to the output",
                tokens[top]
            ),
        });
    }

    let rpn: Vec<&str> = output.iter().map(|&k| tokens[k].as_str()).collect();
    events.push(Event {
        kind: Kind::Done,
        index: None,
        target: 0,
        text: format!("Done!  RPN:  {}", rpn.join(" ")),
    });
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpn(expr: &str) -> Result<String, ParseError> {
        let tokens = tokenize(expr)?;
        let events = build_events(&tokens)?;
        Ok(events
            .last()
            .unwrap()
            .text
            .trim_start_matches("Done!  RPN:  ")
            .to_string())
    }

    #[test]
    fn classic_example() {
        assert_eq!(
            rpn("3 + 4 * 2 / ( 1 - 5 ) ^ 2 ^ 3").unwrap(),
            "3 4 2 * 1 5 - 2 3 ^ ^ / +"
        );
    }

    #[test]
    fn parentheses_and_associativity() {
        assert_eq!(rpn("(1+2)*3").unwrap(), "1 2 + 3 *");
        assert_eq!(rpn("a-b-c").unwrap(), "a b - c -"); // left-assoc
        assert_eq!(rpn("2^3^2").unwrap(), "2 3 2 ^ ^"); // right-assoc
    }

    #[test]
    fn errors() {
        assert_eq!(rpn("(1+2").unwrap_err(), ParseError::Mismatched);
        assert_eq!(rpn("1+2)").unwrap_err(), ParseError::Mismatched);
        assert_eq!(rpn("1 # 2").unwrap_err(), ParseError::BadChar('#'));
        assert_eq!(rpn("   ").unwrap_err(), ParseError::Empty);
    }
}
