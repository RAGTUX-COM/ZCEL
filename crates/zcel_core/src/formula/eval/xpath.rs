//! XPath 1.0 for FILTERXML: the whole expression language and its core
//! function library, over the tree `xml.rs` reads.
//!
//! Where Excel's engine (MSXML) departs from the recommendation, this
//! follows Excel: a name test compares the name as written, prefix and
//! all, so that an unprefixed name finds elements in a default namespace;
//! `number()` takes white space after a minus sign; a number must be
//! separated from a name that follows it. `id()` finds nothing, there
//! being no document type to say which attributes are IDs.

use super::xml::{Document, Kind, is_name_char, is_name_start};
use std::cell::Cell;

/// How deep an expression may nest before it is refused.
const MAX_DEPTH: usize = 128;

/// How many nodes one evaluation may visit: enough for any query over a
/// cell's worth of XML but those built to take hours.
const MAX_VISITS: u64 = 50_000_000;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Literal(String),
    /// A name, with its prefix if it has one; `prefix:*` too.
    Name(String),
    Star,
    Symbol(&'static str),
}

const SYMBOLS: [&str; 20] = [
    "//", "/", "|", "+", "-", "!=", "<=", ">=", "=", "<", ">", "(", ")", "[", "]", ",", "@", "::",
    "..", ".",
];

fn tokens(source: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut rest = source;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '\n', '\r']);
        let Some(c) = rest.chars().next() else {
            return Some(out);
        };
        let next = rest[c.len_utf8()..].chars().next();
        if c.is_ascii_digit() || (c == '.' && next.is_some_and(|n| n.is_ascii_digit())) {
            let len = rest
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(rest.len());
            let (number, after) = rest.split_at(len);
            if number.matches('.').count() > 1 || after.starts_with(is_name_start) {
                return None;
            }
            out.push(Token::Number(number.parse().ok()?));
            rest = after;
        } else if c == '"' || c == '\'' {
            let end = rest[1..].find(c)?;
            out.push(Token::Literal(rest[1..=end].to_owned()));
            rest = &rest[end + 2..];
        } else if c == '*' {
            out.push(Token::Star);
            rest = &rest[1..];
        } else if is_name_start(c) && c != ':' {
            let plain = |s: &str| s.find(|c| !is_name_char(c) || c == ':').unwrap_or(s.len());
            let mut len = plain(rest);
            // A prefix, when one colon and a name or a star follow.
            if let Some(after) = rest[len..].strip_prefix(':') {
                if after.starts_with('*') {
                    len += 2;
                } else if after.starts_with(|c| is_name_start(c) && c != ':') {
                    len += 1 + plain(after);
                }
            }
            out.push(Token::Name(rest[..len].to_owned()));
            rest = &rest[len..];
        } else {
            let symbol = SYMBOLS.iter().find(|s| rest.starts_with(**s))?;
            out.push(Token::Symbol(symbol));
            rest = &rest[symbol.len()..];
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    Own,
}

impl Axis {
    fn named(name: &str) -> Option<Axis> {
        Some(match name {
            "ancestor" => Axis::Ancestor,
            "ancestor-or-self" => Axis::AncestorOrSelf,
            "attribute" => Axis::Attribute,
            "child" => Axis::Child,
            "descendant" => Axis::Descendant,
            "descendant-or-self" => Axis::DescendantOrSelf,
            "following" => Axis::Following,
            "following-sibling" => Axis::FollowingSibling,
            "namespace" => Axis::Namespace,
            "parent" => Axis::Parent,
            "preceding" => Axis::Preceding,
            "preceding-sibling" => Axis::PrecedingSibling,
            "self" => Axis::Own,
            _ => return None,
        })
    }

    /// The kind of node a name or `*` finds along the axis.
    fn principal(self) -> Kind {
        match self {
            Axis::Attribute => Kind::Attribute,
            Axis::Namespace => Kind::Namespace,
            _ => Kind::Element,
        }
    }
}

#[derive(Debug)]
enum Test {
    Name(String),
    Any,
    /// `prefix:*`, holding `prefix:`.
    Prefixed(String),
    Node,
    Text,
    Comment,
    Instruction(Option<String>),
}

#[derive(Debug)]
struct Step {
    axis: Axis,
    test: Test,
    predicates: Vec<Expr>,
}

#[derive(Debug)]
enum Start {
    Root,
    Context,
    /// A parenthesized expression, function call or the like, with the
    /// predicates that filter it.
    Filter(Box<Expr>, Vec<Expr>),
}

#[derive(Debug)]
enum Expr {
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Negate(Box<Expr>),
    Number(f64),
    Literal(String),
    Call(String, Vec<Expr>),
    Path(Start, Vec<Step>),
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

const NODE_TYPES: [&str; 4] = ["node", "text", "comment", "processing-instruction"];

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn is(&self, symbol: &str) -> bool {
        matches!(self.peek(), Some(Token::Symbol(s)) if *s == symbol)
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = self.is(symbol);
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, symbol: &str) -> Option<()> {
        self.eat(symbol).then_some(())
    }

    /// Reads one of `operators` where an operator may stand: there `and`,
    /// `or`, `div` and `mod` are operators and `*` multiplies.
    fn operator(&mut self, operators: &[&'static str]) -> Option<&'static str> {
        let found = match self.peek()? {
            Token::Symbol(s) => operators.iter().find(|o| *o == s),
            Token::Name(n) => operators.iter().find(|o| *o == n),
            Token::Star => operators.iter().find(|o| **o == "*"),
            _ => None,
        }
        .copied()?;
        self.at += 1;
        Some(found)
    }

    /// A chain of `operators` over operands read by `operand`.
    fn chain(
        &mut self,
        operators: &[&'static str],
        operand: fn(&mut Parser) -> Option<Expr>,
    ) -> Option<Expr> {
        let mut left = operand(self)?;
        while let Some(op) = self.operator(operators) {
            left = Expr::Binary(op, Box::new(left), Box::new(operand(self)?));
        }
        Some(left)
    }

    fn expr(&mut self) -> Option<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let e = self.chain(&["or"], |p| {
            p.chain(&["and"], |p| {
                p.chain(&["=", "!="], |p| {
                    p.chain(&["<=", ">=", "<", ">"], |p| {
                        p.chain(&["+", "-"], |p| {
                            p.chain(&["*", "div", "mod"], Parser::unary)
                        })
                    })
                })
            })
        });
        self.depth -= 1;
        e
    }

    fn unary(&mut self) -> Option<Expr> {
        if self.eat("-") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let inner = self.unary()?;
            self.depth -= 1;
            return Some(Expr::Negate(Box::new(inner)));
        }
        self.chain(&["|"], Parser::path)
    }

    /// Whether a primary expression starts here, rather than a step.
    fn at_primary(&self) -> bool {
        match self.peek() {
            Some(Token::Number(_) | Token::Literal(_)) => true,
            Some(Token::Symbol("(")) => true,
            Some(Token::Name(n)) => {
                matches!(self.tokens.get(self.at + 1), Some(Token::Symbol("(")))
                    && !NODE_TYPES.contains(&n.as_str())
            }
            _ => false,
        }
    }

    fn path(&mut self) -> Option<Expr> {
        if self.at_primary() {
            let primary = match self.tokens[self.at].clone() {
                Token::Number(n) => {
                    self.at += 1;
                    Expr::Number(n)
                }
                Token::Literal(s) => {
                    self.at += 1;
                    Expr::Literal(s)
                }
                Token::Name(name) => {
                    self.at += 2;
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    Expr::Call(name, args)
                }
                _ => {
                    self.at += 1;
                    let inner = self.expr()?;
                    self.expect(")")?;
                    inner
                }
            };
            let predicates = self.predicates()?;
            let mut steps = Vec::new();
            if self.is("/") || self.is("//") {
                self.steps(&mut steps)?;
            } else if predicates.is_empty() {
                return Some(primary);
            }
            return Some(Expr::Path(
                Start::Filter(Box::new(primary), predicates),
                steps,
            ));
        }
        let mut steps = Vec::new();
        if self.is("//") {
            self.steps(&mut steps)?;
            return Some(Expr::Path(Start::Root, steps));
        }
        if self.eat("/") {
            if self.at_step() {
                steps.push(self.step()?);
                self.steps(&mut steps)?;
            }
            return Some(Expr::Path(Start::Root, steps));
        }
        steps.push(self.step()?);
        self.steps(&mut steps)?;
        Some(Expr::Path(Start::Context, steps))
    }

    fn at_step(&self) -> bool {
        match self.peek() {
            Some(Token::Name(_) | Token::Star) => true,
            Some(Token::Symbol(s)) => matches!(*s, "@" | "." | ".."),
            _ => false,
        }
    }

    /// The steps that follow `/` and `//`, as long as there are any.
    fn steps(&mut self, steps: &mut Vec<Step>) -> Option<()> {
        loop {
            if self.eat("//") {
                steps.push(Step {
                    axis: Axis::DescendantOrSelf,
                    test: Test::Node,
                    predicates: Vec::new(),
                });
            } else if !self.eat("/") {
                return Some(());
            }
            steps.push(self.step()?);
        }
    }

    fn predicates(&mut self) -> Option<Vec<Expr>> {
        let mut predicates = Vec::new();
        while self.eat("[") {
            predicates.push(self.expr()?);
            self.expect("]")?;
        }
        Some(predicates)
    }

    fn step(&mut self) -> Option<Step> {
        let abbreviated = |axis| Step {
            axis,
            test: Test::Node,
            predicates: Vec::new(),
        };
        if self.eat("..") {
            return Some(abbreviated(Axis::Parent));
        }
        if self.eat(".") {
            return Some(abbreviated(Axis::Own));
        }
        let mut axis = Axis::Child;
        if self.eat("@") {
            axis = Axis::Attribute;
        } else if let (Some(Token::Name(name)), Some(Token::Symbol("::"))) =
            (self.peek(), self.tokens.get(self.at + 1))
        {
            axis = Axis::named(name)?;
            self.at += 2;
        }
        let test = match self.tokens.get(self.at)?.clone() {
            Token::Star => {
                self.at += 1;
                Test::Any
            }
            Token::Name(name) => {
                self.at += 1;
                if NODE_TYPES.contains(&name.as_str()) && self.eat("(") {
                    let test = match name.as_str() {
                        "node" => Test::Node,
                        "text" => Test::Text,
                        "comment" => Test::Comment,
                        _ => match self.peek() {
                            Some(Token::Literal(target)) => {
                                let target = target.clone();
                                self.at += 1;
                                Test::Instruction(Some(target))
                            }
                            _ => Test::Instruction(None),
                        },
                    };
                    self.expect(")")?;
                    test
                } else if let Some(prefix) = name.strip_suffix('*') {
                    Test::Prefixed(prefix.to_owned())
                } else {
                    Test::Name(name)
                }
            }
            _ => return None,
        };
        Some(Step {
            axis,
            test,
            predicates: self.predicates()?,
        })
    }
}

/// A value of the four XPath types; node-sets are kept in document order.
#[derive(Clone, Debug)]
enum Value {
    Nodes(Vec<usize>),
    Boolean(bool),
    Number(f64),
    Text(String),
}

/// The node an expression is evaluated at, its place among the nodes
/// being filtered, and how many they are.
#[derive(Clone, Copy)]
struct Context {
    node: usize,
    position: usize,
    size: usize,
}

/// A number as XPath writes it: no exponent, and no decimal point on a
/// whole number.
fn number_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_owned()
    } else if n.is_infinite() {
        if n > 0. { "Infinity" } else { "-Infinity" }.to_owned()
    } else if n == 0. {
        "0".to_owned()
    } else {
        format!("{n}")
    }
}

/// The number a string reads as: digits with an optional point and minus
/// sign, white space around them, and (as in Excel) after the sign.
fn text_number(s: &str) -> f64 {
    let space = [' ', '\t', '\n', '\r'];
    let s = s.trim_matches(space);
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start_matches(space)),
        None => (false, s),
    };
    let well_formed = !digits.is_empty()
        && digits != "."
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1;
    match digits.parse::<f64>() {
        Ok(n) if well_formed => {
            if negative {
                -n
            } else {
                n
            }
        }
        _ => f64::NAN,
    }
}

/// XPath's rounding: to the nearest whole number, a half going up.
fn round(n: f64) -> f64 {
    if n.is_finite() { (n + 0.5).floor() } else { n }
}

struct Evaluator<'a> {
    doc: &'a Document,
    visits: Cell<u64>,
}

impl Evaluator<'_> {
    fn visit(&self, count: usize) -> Option<()> {
        let left = self.visits.get().checked_sub(count as u64 + 1)?;
        self.visits.set(left);
        Some(())
    }

    fn text(&self, value: &Value) -> String {
        match value {
            Value::Nodes(nodes) => nodes
                .first()
                .map(|&n| self.doc.string_value(n))
                .unwrap_or_default(),
            Value::Boolean(b) => b.to_string(),
            Value::Number(n) => number_text(*n),
            Value::Text(s) => s.clone(),
        }
    }

    fn number(&self, value: &Value) -> f64 {
        match value {
            Value::Number(n) => *n,
            Value::Boolean(b) => f64::from(u8::from(*b)),
            other => text_number(&self.text(other)),
        }
    }

    fn boolean(value: &Value) -> bool {
        match value {
            Value::Nodes(nodes) => !nodes.is_empty(),
            Value::Boolean(b) => *b,
            Value::Number(n) => *n != 0. && !n.is_nan(),
            Value::Text(s) => !s.is_empty(),
        }
    }

    /// The nodes along `axis` from `node`, nearest first: in document
    /// order for the forward axes and reversed for the others.
    fn along(&self, axis: Axis, node: usize) -> Option<Vec<usize>> {
        let nodes = &self.doc.nodes;
        let this = &nodes[node];
        let tree = |i: &usize| {
            !nodes[*i].hidden && !matches!(nodes[*i].kind, Kind::Attribute | Kind::Namespace)
        };
        let in_tree = !matches!(this.kind, Kind::Attribute | Kind::Namespace);
        let ancestors = |from: Option<usize>| -> Vec<usize> {
            std::iter::successors(from, |&i| nodes[i].parent).collect()
        };
        let siblings = || -> &[usize] {
            match this.parent {
                Some(parent) if in_tree => &nodes[parent].children,
                _ => &[],
            }
        };
        let found: Vec<usize> = match axis {
            Axis::Own => vec![node],
            Axis::Parent => this.parent.into_iter().collect(),
            Axis::Ancestor => ancestors(this.parent),
            Axis::AncestorOrSelf => ancestors(Some(node)),
            Axis::Attribute => this.attributes.clone(),
            Axis::Namespace => this.namespaces.clone(),
            Axis::Child => this.children.iter().copied().filter(tree).collect(),
            Axis::Descendant if in_tree => (node + 1..=this.end).filter(tree).collect(),
            Axis::Descendant => Vec::new(),
            Axis::DescendantOrSelf if in_tree => std::iter::once(node)
                .chain((node + 1..=this.end).filter(tree))
                .collect(),
            Axis::DescendantOrSelf => vec![node],
            Axis::Following => (this.end + 1..nodes.len()).filter(tree).collect(),
            Axis::Preceding => {
                let above = ancestors(this.parent);
                (0..node)
                    .rev()
                    .filter(tree)
                    .filter(|i| !above.contains(i))
                    .collect()
            }
            Axis::FollowingSibling => siblings()
                .iter()
                .copied()
                .filter(|&s| s > node)
                .filter(tree)
                .collect(),
            Axis::PrecedingSibling => siblings()
                .iter()
                .copied()
                .filter(|&s| s < node)
                .filter(tree)
                .rev()
                .collect(),
        };
        self.visit(found.len())?;
        Some(found)
    }

    fn passes(&self, step: &Step, node: usize) -> bool {
        let n = &self.doc.nodes[node];
        let principal = n.kind == step.axis.principal();
        match &step.test {
            Test::Node => true,
            Test::Any => principal,
            Test::Name(name) => principal && n.name == *name,
            Test::Prefixed(prefix) => principal && n.name.starts_with(prefix.as_str()),
            Test::Text => n.kind == Kind::Text,
            Test::Comment => n.kind == Kind::Comment,
            Test::Instruction(target) => {
                n.kind == Kind::Instruction && target.as_ref().is_none_or(|t| n.name == *t)
            }
        }
    }

    /// Keeps the nodes of `nodes`, in the order given, for which every
    /// predicate holds; a number as a predicate asks for that position.
    fn filter(&self, mut nodes: Vec<usize>, predicates: &[Expr]) -> Option<Vec<usize>> {
        for predicate in predicates {
            let size = nodes.len();
            let mut kept = Vec::new();
            for (i, &node) in nodes.iter().enumerate() {
                let context = Context {
                    node,
                    position: i + 1,
                    size,
                };
                let holds = match self.eval(predicate, context)? {
                    Value::Number(n) => n == (i + 1) as f64,
                    other => Self::boolean(&other),
                };
                if holds {
                    kept.push(node);
                }
            }
            nodes = kept;
        }
        Some(nodes)
    }

    fn eval(&self, expr: &Expr, context: Context) -> Option<Value> {
        Some(match expr {
            Expr::Number(n) => Value::Number(*n),
            Expr::Literal(s) => Value::Text(s.clone()),
            Expr::Negate(inner) => Value::Number(-self.number(&self.eval(inner, context)?)),
            Expr::Binary(op, left, right) => self.binary(op, left, right, context)?,
            Expr::Call(name, args) => self.call(name, args, context)?,
            Expr::Path(start, steps) => {
                let mut nodes = match start {
                    Start::Root => vec![0],
                    Start::Context => vec![context.node],
                    Start::Filter(inner, predicates) => match self.eval(inner, context)? {
                        Value::Nodes(nodes) => self.filter(nodes, predicates)?,
                        _ => return None,
                    },
                };
                for step in steps {
                    let mut next = Vec::new();
                    for &node in &nodes {
                        let mut found = self.along(step.axis, node)?;
                        found.retain(|&n| self.passes(step, n));
                        next.extend(self.filter(found, &step.predicates)?);
                    }
                    next.sort_unstable();
                    next.dedup();
                    nodes = next;
                }
                Value::Nodes(nodes)
            }
        })
    }

    fn binary(&self, op: &str, left: &Expr, right: &Expr, context: Context) -> Option<Value> {
        let a = self.eval(left, context)?;
        if op == "or" || op == "and" {
            let a = Self::boolean(&a);
            if a == (op == "or") {
                return Some(Value::Boolean(a));
            }
            return Some(Value::Boolean(Self::boolean(&self.eval(right, context)?)));
        }
        let b = self.eval(right, context)?;
        Some(match op {
            "|" => match (a, b) {
                (Value::Nodes(mut a), Value::Nodes(b)) => {
                    a.extend(b);
                    a.sort_unstable();
                    a.dedup();
                    Value::Nodes(a)
                }
                _ => return None,
            },
            "=" | "!=" | "<" | "<=" | ">" | ">=" => Value::Boolean(self.compare(op, &a, &b)?),
            _ => {
                let (a, b) = (self.number(&a), self.number(&b));
                Value::Number(match op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "div" => a / b,
                    // The remainder has the sign of the dividend.
                    _ => a % b,
                })
            }
        })
    }

    /// A comparison, by the rules for each pairing of types: a node-set
    /// holds if any of its nodes does.
    fn compare(&self, op: &str, a: &Value, b: &Value) -> Option<bool> {
        let equality = op == "=" || op == "!=";
        let numbers = |x: f64, y: f64| match op {
            "=" => x == y,
            "!=" => x != y,
            "<" => x < y,
            "<=" => x <= y,
            ">" => x > y,
            _ => x >= y,
        };
        let texts = |x: &str, y: &str| match op {
            "=" => x == y,
            "!=" => x != y,
            _ => numbers(text_number(x), text_number(y)),
        };
        let values = |nodes: &[usize]| -> Option<Vec<String>> {
            self.visit(nodes.len())?;
            Some(nodes.iter().map(|&n| self.doc.string_value(n)).collect())
        };
        Some(match (a, b) {
            (Value::Nodes(x), Value::Nodes(y)) => {
                let (x, y) = (values(x)?, values(y)?);
                self.visit(x.len() * y.len())?;
                x.iter().any(|x| y.iter().any(|y| texts(x, y)))
            }
            (Value::Nodes(_), Value::Boolean(y)) => {
                let x = Self::boolean(a);
                if equality {
                    (x == *y) == (op == "=")
                } else {
                    numbers(f64::from(u8::from(x)), f64::from(u8::from(*y)))
                }
            }
            (Value::Boolean(x), Value::Nodes(_)) => {
                let y = Self::boolean(b);
                if equality {
                    (*x == y) == (op == "=")
                } else {
                    numbers(f64::from(u8::from(*x)), f64::from(u8::from(y)))
                }
            }
            (Value::Nodes(x), Value::Number(y)) => {
                values(x)?.iter().any(|x| numbers(text_number(x), *y))
            }
            (Value::Number(x), Value::Nodes(y)) => {
                values(y)?.iter().any(|y| numbers(*x, text_number(y)))
            }
            (Value::Nodes(x), Value::Text(y)) => values(x)?.iter().any(|x| texts(x, y)),
            (Value::Text(x), Value::Nodes(y)) => values(y)?.iter().any(|y| texts(x, y)),
            _ if !equality => numbers(self.number(a), self.number(b)),
            (Value::Boolean(_), _) | (_, Value::Boolean(_)) => {
                (Self::boolean(a) == Self::boolean(b)) == (op == "=")
            }
            (Value::Number(_), _) | (_, Value::Number(_)) => {
                numbers(self.number(a), self.number(b))
            }
            _ => texts(&self.text(a), &self.text(b)),
        })
    }

    fn call(&self, name: &str, args: &[Expr], context: Context) -> Option<Value> {
        let arg = |i: usize| self.eval(&args[i], context);
        let text = |i: usize| -> Option<String> { Some(self.text(&arg(i)?)) };
        let number = |i: usize| -> Option<f64> { Some(self.number(&arg(i)?)) };
        // The argument's string value, or the context node's without one.
        let text_or_context = || -> Option<String> {
            match args.len() {
                0 => Some(self.doc.string_value(context.node)),
                1 => text(0),
                _ => None,
            }
        };
        // The first node of the argument, or the context node without one.
        let node_or_context = || -> Option<Option<usize>> {
            match args.len() {
                0 => Some(Some(context.node)),
                1 => match arg(0)? {
                    Value::Nodes(nodes) => Some(nodes.first().copied()),
                    _ => None,
                },
                _ => None,
            }
        };
        let arity = |n: usize| (args.len() == n).then_some(());
        let chars = |s: &str| s.chars().collect::<Vec<char>>();
        Some(match name {
            "last" => {
                arity(0)?;
                Value::Number(context.size as f64)
            }
            "position" => {
                arity(0)?;
                Value::Number(context.position as f64)
            }
            "count" => {
                arity(1)?;
                match arg(0)? {
                    Value::Nodes(nodes) => Value::Number(nodes.len() as f64),
                    _ => return None,
                }
            }
            "id" => {
                arity(1)?;
                arg(0)?;
                Value::Nodes(Vec::new())
            }
            "name" | "local-name" | "namespace-uri" => {
                let node = node_or_context()?.map(|n| &self.doc.nodes[n]);
                let named = node.filter(|n| {
                    matches!(
                        n.kind,
                        Kind::Element | Kind::Attribute | Kind::Instruction | Kind::Namespace
                    )
                });
                Value::Text(match (name, named) {
                    (_, None) => String::new(),
                    ("name", Some(n)) => n.name.clone(),
                    ("local-name", Some(n)) => {
                        n.name.rsplit(':').next().unwrap_or_default().to_owned()
                    }
                    (_, Some(n)) => n.uri.clone(),
                })
            }
            "string" => Value::Text(text_or_context()?),
            "concat" => {
                if args.len() < 2 {
                    return None;
                }
                let mut out = String::new();
                for i in 0..args.len() {
                    out.push_str(&text(i)?);
                }
                Value::Text(out)
            }
            "starts-with" => {
                arity(2)?;
                Value::Boolean(text(0)?.starts_with(&text(1)?))
            }
            "contains" => {
                arity(2)?;
                Value::Boolean(text(0)?.contains(&text(1)?))
            }
            "substring-before" => {
                arity(2)?;
                let (s, find) = (text(0)?, text(1)?);
                Value::Text(s.find(&find).map_or("", |i| &s[..i]).to_owned())
            }
            "substring-after" => {
                arity(2)?;
                let (s, find) = (text(0)?, text(1)?);
                Value::Text(
                    s.find(&find)
                        .map_or("", |i| &s[i + find.len()..])
                        .to_owned(),
                )
            }
            "substring" => {
                if args.len() != 2 && args.len() != 3 {
                    return None;
                }
                let s = chars(&text(0)?);
                let start = round(number(1)?);
                let end = if args.len() == 3 {
                    start + round(number(2)?)
                } else {
                    f64::INFINITY
                };
                // A character is in when its position is at or after the
                // start and before the end; NaN keeps none.
                Value::Text(
                    s.iter()
                        .enumerate()
                        .filter(|(i, _)| {
                            let position = (*i + 1) as f64;
                            position >= start && position < end
                        })
                        .map(|(_, c)| *c)
                        .collect(),
                )
            }
            "string-length" => Value::Number(text_or_context()?.chars().count() as f64),
            "normalize-space" => Value::Text(
                text_or_context()?
                    .split([' ', '\t', '\n', '\r'])
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            "translate" => {
                arity(3)?;
                let (from, to) = (chars(&text(1)?), chars(&text(2)?));
                Value::Text(
                    text(0)?
                        .chars()
                        .filter_map(|c| match from.iter().position(|f| *f == c) {
                            None => Some(c),
                            Some(i) => to.get(i).copied(),
                        })
                        .collect(),
                )
            }
            "boolean" => {
                arity(1)?;
                Value::Boolean(Self::boolean(&arg(0)?))
            }
            "not" => {
                arity(1)?;
                Value::Boolean(!Self::boolean(&arg(0)?))
            }
            "true" => {
                arity(0)?;
                Value::Boolean(true)
            }
            "false" => {
                arity(0)?;
                Value::Boolean(false)
            }
            "lang" => {
                arity(1)?;
                let wanted = text(0)?.to_lowercase();
                let nodes = &self.doc.nodes;
                let language = std::iter::successors(Some(context.node), |&i| nodes[i].parent)
                    .find_map(|i| {
                        nodes[i]
                            .attributes
                            .iter()
                            .map(|&a| &nodes[a])
                            .find(|a| a.name == "xml:lang")
                    })
                    .map(|a| a.value.to_lowercase());
                Value::Boolean(language.is_some_and(|l| {
                    l == wanted
                        || l.strip_prefix(&wanted)
                            .is_some_and(|rest| rest.starts_with('-'))
                }))
            }
            "number" => Value::Number(match args.len() {
                0 => text_number(&self.doc.string_value(context.node)),
                1 => number(0)?,
                _ => return None,
            }),
            "sum" => {
                arity(1)?;
                match arg(0)? {
                    Value::Nodes(nodes) => {
                        self.visit(nodes.len())?;
                        Value::Number(
                            nodes
                                .iter()
                                .map(|&n| text_number(&self.doc.string_value(n)))
                                .sum(),
                        )
                    }
                    _ => return None,
                }
            }
            "floor" => {
                arity(1)?;
                Value::Number(number(0)?.floor())
            }
            "ceiling" => {
                arity(1)?;
                Value::Number(number(0)?.ceil())
            }
            "round" => {
                arity(1)?;
                Value::Number(round(number(0)?))
            }
            _ => return None,
        })
    }
}

/// The nodes `xpath` selects from `doc`, in document order, or `None`
/// where the expression is not XPath or does not give a node-set.
pub(super) fn select(doc: &Document, xpath: &str) -> Option<Vec<usize>> {
    let mut parser = Parser {
        tokens: tokens(xpath)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.expr()?;
    if parser.at != parser.tokens.len() {
        return None;
    }
    // Steps for one visit, of those the formula has.
    const VISIT: u64 = 32;
    let visits = MAX_VISITS.min(super::meter::steps_left() / VISIT);
    let evaluator = Evaluator {
        doc,
        visits: Cell::new(visits),
    };
    let context = Context {
        node: 0,
        position: 1,
        size: 1,
    };
    let found = evaluator.eval(&expr, context);
    super::spend(VISIT * (visits - evaluator.visits.get()));
    if found.is_none() && visits < MAX_VISITS {
        // It may be for want of them.
        super::spend(u64::MAX);
    }
    match found? {
        Value::Nodes(nodes) => Some(nodes),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_nested_without_end_are_refused_not_run() {
        let doc = Document::parse("<a><b>1</b></a>").expect("a document");
        assert_eq!(select(&doc, "//b").map(|nodes| nodes.len()), Some(1));
        assert_eq!(select(&doc, &"(".repeat(100_000)), None);
        assert_eq!(select(&doc, &format!("{}1", "-".repeat(100_000))), None);
        assert_eq!(select(&doc, &format!("//b{}", "[b".repeat(100_000))), None);
    }

    #[test]
    fn a_query_that_would_take_hours_is_refused() {
        let xml = format!("<a>{}</a>", "<b/>".repeat(4000));
        let doc = Document::parse(&xml).expect("a document");
        assert_eq!(select(&doc, "//b[//b[//b[//b]]]"), None);
        assert_eq!(select(&doc, "//b").map(|nodes| nodes.len()), Some(4000));
    }

    #[test]
    fn elements_nest_as_deep_as_the_text_goes() {
        let xml = format!("{}x{}", "<a>".repeat(10_000), "</a>".repeat(10_000));
        let doc = Document::parse(&xml).expect("a document");
        assert_eq!(
            select(&doc, "//a[not(a)]").map(|nodes| nodes.len()),
            Some(1)
        );
    }
}
