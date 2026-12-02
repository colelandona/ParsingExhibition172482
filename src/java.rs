//! A lexer and a recursive-descent parser for a subset of Java.
//!
//! The parser is instrumented: instead of just returning a tree it records a
//! list of `Event`s (open a rule, consume a token, wrap an expression, close a
//! rule). The visualizer replays any prefix of that list to show exactly how
//! the tree looked at that moment, so stepping backwards is free.
//!
//! Expressions use precedence climbing (Pratt parsing), the recursive cousin
//! of the shunting-yard algorithm: "binding power" plays the role of operator
//! precedence and the call stack plays the role of the operator stack.

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokKind {
    Keyword,
    Ident,
    Int,
    Float,
    Str,
    Char,
    Op,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokKind,
    pub text: String,
    pub line: usize,
    pub col: usize,
    /// Exclusive end column (tokens never span lines).
    pub end: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JavaError {
    pub msg: String,
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

const KEYWORDS: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const",
    "continue", "default", "do", "double", "else", "enum", "extends", "final", "finally", "float",
    "for", "goto", "if", "implements", "import", "instanceof", "int", "interface", "long",
    "native", "new", "package", "private", "protected", "public", "return", "short", "static",
    "strictfp", "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try",
    "void", "volatile", "while", "true", "false", "null",
];

const MODIFIERS: &[&str] = &[
    "public", "private", "protected", "static", "final", "abstract", "synchronized", "volatile",
    "transient", "native", "strictfp",
];

const PRIMITIVES: &[&str] = &["int", "long", "double", "float", "boolean", "char", "byte", "short"];

// Note: ">>" and ">>>" are deliberately *not* lexed as single tokens, so that
// nested generics like List<List<String>> work. The expression parser glues
// adjacent '>' tokens back into shift operators.
const TWO_CHAR: &[&str] = &[
    "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
    "^=", "<<", "->", "::",
];

fn is_primitive(s: &str) -> bool {
    PRIMITIVES.contains(&s)
}

pub fn lex(src: &str) -> Result<(Vec<Token>, Vec<Span>), JavaError> {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let (mut i, mut line, mut col) = (0usize, 0usize, 0usize);
    let mut tokens = Vec::new();
    let mut comments = Vec::new();
    let err = |msg: &str, line: usize, col: usize, len: usize| JavaError {
        msg: msg.to_string(),
        line,
        col,
        len: len.max(1),
    };

    while i < n {
        let c = chars[i];
        if c == '\n' {
            i += 1;
            line += 1;
            col = 0;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            let start = col;
            while i < n && chars[i] != '\n' {
                i += 1;
                col += 1;
            }
            comments.push(Span { line, col: start, end: col });
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let (sl, sc) = (line, col);
            let mut seg = col;
            let mut closed = false;
            i += 2;
            col += 2;
            while i < n {
                if chars[i] == '*' && i + 1 < n && chars[i + 1] == '/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if chars[i] == '\n' {
                    comments.push(Span { line, col: seg, end: col });
                    i += 1;
                    line += 1;
                    col = 0;
                    seg = 0;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            comments.push(Span { line, col: seg, end: col });
            if !closed {
                return Err(err("Unterminated comment", sl, sc, 2));
            }
            continue;
        }

        let start = i;
        let kind;
        if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            kind = if KEYWORDS.contains(&word.as_str()) { TokKind::Keyword } else { TokKind::Ident };
        } else if c.is_ascii_digit() {
            let mut float = false;
            i += 1;
            if c == '0' && i < n && (chars[i] == 'x' || chars[i] == 'X') {
                i += 1;
                while i < n && chars[i].is_ascii_alphanumeric() {
                    i += 1;
                }
            } else {
                while i < n && (chars[i].is_ascii_digit() || chars[i] == '_') {
                    i += 1;
                }
                if i + 1 < n && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                    float = true;
                    i += 1;
                    while i < n && (chars[i].is_ascii_digit() || chars[i] == '_') {
                        i += 1;
                    }
                }
                if i < n && (chars[i] == 'e' || chars[i] == 'E') {
                    let mut j = i + 1;
                    if j < n && (chars[j] == '+' || chars[j] == '-') {
                        j += 1;
                    }
                    if j < n && chars[j].is_ascii_digit() {
                        float = true;
                        i = j;
                        while i < n && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                if i < n && (chars[i] == 'l' || chars[i] == 'L') {
                    i += 1;
                } else if i < n && matches!(chars[i], 'f' | 'F' | 'd' | 'D') {
                    float = true;
                    i += 1;
                }
            }
            kind = if float { TokKind::Float } else { TokKind::Int };
        } else if c == '"' || c == '\'' {
            let quote = c;
            i += 1;
            loop {
                if i >= n || chars[i] == '\n' {
                    let len = i.min(n) - start;
                    return Err(err("Unterminated string or character literal", line, col, len));
                }
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            kind = if quote == '"' { TokKind::Str } else { TokKind::Char };
        } else {
            let two: String = if i + 1 < n { chars[i..i + 2].iter().collect() } else { String::new() };
            if TWO_CHAR.contains(&two.as_str()) {
                i += 2;
            } else if "+-*/%=<>!~?:;,.(){}[]&|^@".contains(c) {
                i += 1;
            } else {
                return Err(err(&format!("Unexpected character '{c}'"), line, col, 1));
            }
            kind = TokKind::Op;
        }

        let len = i - start;
        tokens.push(Token { kind, text: chars[start..i].iter().collect(), line, col, end: col + len });
        col += len;
    }
    tokens.push(Token { kind: TokKind::Eof, text: String::new(), line, col, end: col });
    Ok((tokens, comments))
}

// ---------------------------------------------------------------------------
// Events and replayable tree
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Ev {
    /// A grammar rule starts; the new node becomes the innermost open rule.
    Open { id: usize, rule: &'static str, parent: Option<usize> },
    /// A token is consumed and attached to the innermost open rule.
    Leaf { id: usize, token: usize, parent: usize },
    /// A new rule node is inserted *above* an already-parsed node
    /// (the left operand of a binary operator, the target of a call, ...).
    Wrap { id: usize, rule: &'static str, child: usize },
    Close { id: usize },
    Error,
}

#[derive(Debug, Clone)]
pub struct Event {
    pub ev: Ev,
    pub text: String,
    /// Index of the lookahead token after this event.
    pub next: usize,
}

pub struct Analysis {
    pub tokens: Vec<Token>,
    pub comments: Vec<Span>,
    pub events: Vec<Event>,
    pub node_count: usize,
    pub error: Option<JavaError>,
}

#[derive(Debug, Clone)]
pub struct Node {
    /// Rule name; empty for leaves.
    pub rule: &'static str,
    pub token: Option<usize>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub nodes: Vec<Option<Node>>,
    pub root: Option<usize>,
    /// Currently open rules, outermost first (the parser's call stack).
    pub stack: Vec<usize>,
    /// Number of tokens consumed so far.
    pub consumed: usize,
    /// Node touched by the most recent event.
    pub last: Option<usize>,
    /// Lookahead token index.
    pub next_token: usize,
}

/// Rebuild the tree as it looked after the first `count` events.
pub fn replay(events: &[Event], count: usize, node_count: usize) -> Tree {
    let count = count.min(events.len());
    let mut t = Tree {
        nodes: vec![None; node_count],
        root: None,
        stack: Vec::new(),
        consumed: 0,
        last: None,
        next_token: events[..count].last().map(|e| e.next).unwrap_or(0),
    };
    for event in &events[..count] {
        match &event.ev {
            Ev::Open { id, rule, parent } => {
                t.nodes[*id] = Some(Node { rule, token: None, parent: *parent, children: vec![], open: true });
                match parent {
                    Some(p) => {
                        if let Some(pn) = t.nodes[*p].as_mut() {
                            pn.children.push(*id);
                        }
                    }
                    None => t.root = Some(*id),
                }
                t.stack.push(*id);
                t.last = Some(*id);
            }
            Ev::Leaf { id, token, parent } => {
                t.nodes[*id] =
                    Some(Node { rule: "", token: Some(*token), parent: Some(*parent), children: vec![], open: false });
                if let Some(pn) = t.nodes[*parent].as_mut() {
                    pn.children.push(*id);
                }
                t.consumed += 1;
                t.last = Some(*id);
            }
            Ev::Wrap { id, rule, child } => {
                let old_parent = t.nodes[*child].as_ref().and_then(|n| n.parent);
                t.nodes[*id] =
                    Some(Node { rule, token: None, parent: old_parent, children: vec![*child], open: true });
                match old_parent {
                    Some(p) => {
                        if let Some(pn) = t.nodes[p].as_mut() {
                            for c in pn.children.iter_mut() {
                                if *c == *child {
                                    *c = *id;
                                }
                            }
                        }
                    }
                    None => t.root = Some(*id),
                }
                if let Some(cn) = t.nodes[*child].as_mut() {
                    cn.parent = Some(*id);
                }
                t.stack.push(*id);
                t.last = Some(*id);
            }
            Ev::Close { id } => {
                if let Some(n) = t.nodes[*id].as_mut() {
                    n.open = false;
                }
                if let Some(pos) = t.stack.iter().rposition(|x| x == id) {
                    t.stack.truncate(pos);
                }
                t.last = Some(*id);
            }
            Ev::Error => {}
        }
    }
    t
}

// ---------------------------------------------------------------------------
// The parser
// ---------------------------------------------------------------------------

type PResult<T> = Result<T, JavaError>;

/// Binding power above every binary operator: used for prefix operands.
const UNARY_BP: u8 = 26;

struct Infix {
    ntok: usize,
    lbp: u8,
    rbp: u8,
    rule: &'static str,
    ternary: bool,
    instanceof: bool,
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    events: Vec<Event>,
    rules: Vec<&'static str>,
    stack: Vec<usize>,
}

fn describe(rule: &str) -> String {
    match rule {
        "CompilationUnit" => "Start of file: optional package and imports, then type declarations".into(),
        "PackageDecl" => "Package declaration: 'package' qualified.name ';'".into(),
        "ImportDecl" => "Import declaration: 'import' qualified.name ';'".into(),
        "ClassDecl" => "Class declaration: modifiers, 'class', a name, optional extends/implements, a body".into(),
        "ClassBody" => "Class body: '{' members '}'".into(),
        "MethodDecl" => "Method: modifiers, return type, name, parameters, then a body or ';'".into(),
        "ConstructorDecl" => "Constructor: modifiers, class name, parameters, body".into(),
        "FieldDecl" => "Field: modifiers, a type, then one or more declarators and ';'".into(),
        "Modifiers" => "Modifiers: a run of keywords like public / static / final".into(),
        "Parameters" => "Parameter list: '(' parameter {',' parameter} ')'".into(),
        "Parameter" => "Parameter: a type followed by a name".into(),
        "VarDeclarator" => "Declarator: a name with an optional '= initializer'".into(),
        "Type" => "Type: a primitive or a (qualified, maybe generic) name, with optional [] dimensions".into(),
        "TypeArgs" => "Type arguments: '<' type {',' type} '>'".into(),
        "Block" => "Block: '{' statements '}'".into(),
        "IfStmt" => "if statement: 'if' '(' condition ')' statement ['else' statement]".into(),
        "WhileStmt" => "while statement: 'while' '(' condition ')' statement".into(),
        "DoStmt" => "do-while statement: 'do' statement 'while' '(' condition ')' ';'".into(),
        "ForStmt" => "for statement: 'for' '(' init ';' condition ';' update ')' statement".into(),
        "ReturnStmt" => "return statement: 'return' [expression] ';'".into(),
        "LocalVarDecl" => "Local variable declaration: a type, then declarators".into(),
        "ExprStmt" => "Expression statement: an expression followed by ';'".into(),
        "UnaryExpr" => "Prefix operator: parse its operand with the tightest binding power".into(),
        "ParenExpr" => "Parenthesised expression: '(' expression ')'".into(),
        "CastExpr" => "Cast: '(' type ')' followed by an operand".into(),
        "NewExpr" => "Object or array creation: 'new' type, then arguments or dimensions".into(),
        "Arguments" => "Argument list: '(' [expression {',' expression}] ')'".into(),
        "Literal" => "Literal value".into(),
        "Name" => "Simple name".into(),
        _ => format!("Enter rule {rule}"),
    }
}

impl Parser {
    // ---- low-level helpers ----------------------------------------------

    fn tok(&self, k: usize) -> &Token {
        &self.toks[(self.pos + k).min(self.toks.len() - 1)]
    }

    fn tok_abs(&self, i: usize) -> &Token {
        &self.toks[i.min(self.toks.len() - 1)]
    }

    fn at(&self, s: &str) -> bool {
        self.at_k(0, s)
    }

    fn at_k(&self, k: usize, s: &str) -> bool {
        let t = self.tok(k);
        t.kind != TokKind::Str && t.kind != TokKind::Char && t.text == s
    }

    fn at_eof(&self) -> bool {
        self.tok(0).kind == TokKind::Eof
    }

    /// True when token k and token k+1 touch each other (no whitespace).
    fn adjacent(&self, k: usize) -> bool {
        let (a, b) = (self.tok(k), self.tok(k + 1));
        a.line == b.line && a.end == b.col
    }

    fn found(&self) -> String {
        if self.at_eof() {
            "end of file".to_string()
        } else {
            format!("'{}'", self.tok(0).text)
        }
    }

    fn err_here(&self, msg: String) -> JavaError {
        let t = self.tok(0);
        JavaError { msg, line: t.line, col: t.col, len: (t.end - t.col).max(1) }
    }

    fn emit(&mut self, ev: Ev, text: String) {
        let next = self.pos;
        self.events.push(Event { ev, text, next });
    }

    fn new_node(&mut self, rule: &'static str) -> usize {
        self.rules.push(rule);
        self.rules.len() - 1
    }

    fn open(&mut self, rule: &'static str) -> usize {
        let parent = self.stack.last().copied();
        let id = self.new_node(rule);
        self.emit(Ev::Open { id, rule, parent }, describe(rule));
        self.stack.push(id);
        id
    }

    fn close(&mut self, id: usize) {
        let rule = self.rules[id];
        self.stack.pop();
        self.emit(Ev::Close { id }, format!("Finish {rule}"));
    }

    fn wrap(&mut self, rule: &'static str, child: usize, text: String) -> usize {
        let id = self.new_node(rule);
        self.emit(Ev::Wrap { id, rule, child }, text);
        self.stack.push(id);
        id
    }

    fn leaf(&mut self, role: &str) -> PResult<usize> {
        if self.at_eof() {
            return Err(self.err_here(format!("Unexpected end of file (expected {role})")));
        }
        let parent = *self.stack.last().expect("a leaf always has an open rule");
        let id = self.new_node("");
        let token = self.pos;
        let text = self.toks[token].text.clone();
        self.pos += 1;
        self.emit(Ev::Leaf { id, token, parent }, format!("Consume {text} as {role}"));
        Ok(id)
    }

    fn expect(&mut self, s: &str, role: &str) -> PResult<usize> {
        if self.at(s) {
            self.leaf(role)
        } else {
            Err(self.err_here(format!("Expected '{s}' but found {}", self.found())))
        }
    }

    fn expect_ident(&mut self, role: &str) -> PResult<usize> {
        if self.tok(0).kind == TokKind::Ident {
            self.leaf(role)
        } else {
            Err(self.err_here(format!("Expected {role} but found {}", self.found())))
        }
    }

    // ---- lookahead (never emits events) ----------------------------------

    fn skip_modifiers(&self, mut k: usize) -> usize {
        loop {
            let t = self.tok_abs(k);
            if MODIFIERS.contains(&t.text.as_str()) && t.kind == TokKind::Keyword {
                k += 1;
            } else if t.text == "@" && self.tok_abs(k + 1).kind == TokKind::Ident {
                k += 2;
            } else {
                return k;
            }
        }
    }

    fn skip_type(&self, mut k: usize) -> Option<usize> {
        let t = self.tok_abs(k);
        if is_primitive(&t.text) || t.text == "void" {
            k += 1;
        } else if t.kind == TokKind::Ident {
            k += 1;
            while self.tok_abs(k).text == "." && self.tok_abs(k + 1).kind == TokKind::Ident {
                k += 2;
            }
            if self.tok_abs(k).text == "<" {
                k = self.skip_type_args(k)?;
            }
        } else {
            return None;
        }
        while self.tok_abs(k).text == "[" && self.tok_abs(k + 1).text == "]" {
            k += 2;
        }
        Some(k)
    }

    fn skip_type_args(&self, mut k: usize) -> Option<usize> {
        let mut depth = 0i32;
        loop {
            let t = self.tok_abs(k);
            match t.text.as_str() {
                "<" => depth += 1,
                ">" => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k + 1);
                    }
                }
                "," | "." | "?" | "[" | "]" | "&" | "extends" | "super" => {}
                s if t.kind == TokKind::Ident || is_primitive(s) => {}
                _ => return None,
            }
            k += 1;
        }
    }

    fn is_local_var_decl(&self) -> bool {
        let mut k = self.pos;
        if self.tok_abs(k).text == "final" {
            k += 1;
        }
        match self.skip_type(k) {
            Some(k2) => {
                self.tok_abs(k2).kind == TokKind::Ident
                    && matches!(self.tok_abs(k2 + 1).text.as_str(), "=" | ";" | "," | ":" | "[")
            }
            None => false,
        }
    }

    fn is_foreach(&self) -> bool {
        let mut k = self.pos;
        if self.tok_abs(k).text == "final" {
            k += 1;
        }
        match self.skip_type(k) {
            Some(k2) => self.tok_abs(k2).kind == TokKind::Ident && self.tok_abs(k2 + 1).text == ":",
            None => false,
        }
    }

    // ---- declarations ----------------------------------------------------

    fn compilation_unit(&mut self) -> PResult<()> {
        let n = self.open("CompilationUnit");
        if self.at("package") {
            let p = self.open("PackageDecl");
            self.leaf("keyword")?;
            self.qualified_name(false)?;
            self.expect(";", "';'")?;
            self.close(p);
        }
        while self.at("import") {
            let p = self.open("ImportDecl");
            self.leaf("keyword")?;
            if self.at("static") {
                self.leaf("modifier")?;
            }
            self.qualified_name(true)?;
            self.expect(";", "';'")?;
            self.close(p);
        }
        while !self.at_eof() {
            self.type_decl()?;
        }
        self.close(n);
        Ok(())
    }

    fn qualified_name(&mut self, allow_star: bool) -> PResult<()> {
        let n = self.open("QualifiedName");
        self.expect_ident("a name")?;
        while self.at(".") && (self.tok(1).kind == TokKind::Ident || (allow_star && self.at_k(1, "*"))) {
            self.leaf("'.'")?;
            self.leaf("name part")?;
        }
        self.close(n);
        Ok(())
    }

    fn modifiers(&mut self) -> PResult<()> {
        let is_mod = |p: &Parser| {
            (p.tok(0).kind == TokKind::Keyword && MODIFIERS.contains(&p.tok(0).text.as_str()))
                || (p.at("@") && p.tok(1).kind == TokKind::Ident)
        };
        if !is_mod(self) {
            return Ok(());
        }
        let n = self.open("Modifiers");
        while is_mod(self) {
            if self.at("@") {
                let a = self.open("Annotation");
                self.leaf("'@'")?;
                self.leaf("annotation name")?;
                self.close(a);
            } else {
                self.leaf("modifier")?;
            }
        }
        self.close(n);
        Ok(())
    }

    fn type_decl(&mut self) -> PResult<()> {
        let k = self.skip_modifiers(self.pos);
        let t = self.tok_abs(k);
        if t.text == "class" {
            self.class_decl()
        } else if matches!(t.text.as_str(), "interface" | "enum") {
            let msg = format!("'{}' declarations are not supported by this demo parser", t.text);
            Err(JavaError { msg, line: t.line, col: t.col, len: (t.end - t.col).max(1) })
        } else {
            let msg = format!(
                "Expected 'class' but found {}",
                if t.kind == TokKind::Eof { "end of file".to_string() } else { format!("'{}'", t.text) }
            );
            Err(JavaError { msg, line: t.line, col: t.col, len: (t.end - t.col).max(1) })
        }
    }

    fn class_decl(&mut self) -> PResult<()> {
        let n = self.open("ClassDecl");
        self.modifiers()?;
        self.leaf("keyword")?;
        self.expect_ident("class name")?;
        if self.at("extends") {
            let e = self.open("Extends");
            self.leaf("keyword")?;
            self.type_()?;
            self.close(e);
        }
        if self.at("implements") {
            let e = self.open("Implements");
            self.leaf("keyword")?;
            self.type_()?;
            while self.at(",") {
                self.leaf("','")?;
                self.type_()?;
            }
            self.close(e);
        }
        self.class_body()?;
        self.close(n);
        Ok(())
    }

    fn class_body(&mut self) -> PResult<()> {
        let n = self.open("ClassBody");
        self.expect("{", "'{'")?;
        while !self.at("}") && !self.at_eof() {
            self.member()?;
        }
        self.expect("}", "'}'")?;
        self.close(n);
        Ok(())
    }

    fn member(&mut self) -> PResult<()> {
        let k = self.skip_modifiers(self.pos);
        if self.tok_abs(k).kind == TokKind::Ident && self.tok_abs(k + 1).text == "(" {
            return self.constructor_decl();
        }
        if let Some(k2) = self.skip_type(k) {
            if self.tok_abs(k2).kind == TokKind::Ident && self.tok_abs(k2 + 1).text == "(" {
                return self.method_decl();
            }
        }
        self.field_decl()
    }

    fn constructor_decl(&mut self) -> PResult<()> {
        let n = self.open("ConstructorDecl");
        self.modifiers()?;
        self.leaf("constructor name")?;
        self.parameters()?;
        self.block()?;
        self.close(n);
        Ok(())
    }

    fn method_decl(&mut self) -> PResult<()> {
        let n = self.open("MethodDecl");
        self.modifiers()?;
        self.type_()?;
        self.expect_ident("method name")?;
        self.parameters()?;
        if self.at("throws") {
            let t = self.open("Throws");
            self.leaf("keyword")?;
            self.type_()?;
            while self.at(",") {
                self.leaf("','")?;
                self.type_()?;
            }
            self.close(t);
        }
        if self.at("{") {
            self.block()?;
        } else {
            self.expect(";", "';' (no method body)")?;
        }
        self.close(n);
        Ok(())
    }

    fn field_decl(&mut self) -> PResult<()> {
        let n = self.open("FieldDecl");
        self.modifiers()?;
        self.type_()?;
        self.declarators()?;
        self.expect(";", "';'")?;
        self.close(n);
        Ok(())
    }

    fn parameters(&mut self) -> PResult<()> {
        let n = self.open("Parameters");
        self.expect("(", "'('")?;
        if !self.at(")") {
            self.parameter()?;
            while self.at(",") {
                self.leaf("','")?;
                self.parameter()?;
            }
        }
        self.expect(")", "')'")?;
        self.close(n);
        Ok(())
    }

    fn parameter(&mut self) -> PResult<()> {
        let n = self.open("Parameter");
        if self.at("final") {
            self.leaf("modifier")?;
        }
        self.type_()?;
        self.expect_ident("parameter name")?;
        self.close(n);
        Ok(())
    }

    fn declarators(&mut self) -> PResult<()> {
        self.declarator()?;
        while self.at(",") {
            self.leaf("','")?;
            self.declarator()?;
        }
        Ok(())
    }

    fn declarator(&mut self) -> PResult<()> {
        let n = self.open("VarDeclarator");
        self.expect_ident("variable name")?;
        while self.at("[") && self.at_k(1, "]") {
            self.leaf("'['")?;
            self.leaf("']'")?;
        }
        if self.at("=") {
            self.leaf("'='")?;
            self.initializer()?;
        }
        self.close(n);
        Ok(())
    }

    fn initializer(&mut self) -> PResult<()> {
        if self.at("{") {
            self.array_init()
        } else {
            self.expr().map(|_| ())
        }
    }

    fn array_init(&mut self) -> PResult<()> {
        let n = self.open("ArrayInit");
        self.expect("{", "'{'")?;
        if !self.at("}") {
            self.initializer()?;
            while self.at(",") {
                self.leaf("','")?;
                if self.at("}") {
                    break;
                }
                self.initializer()?;
            }
        }
        self.expect("}", "'}'")?;
        self.close(n);
        Ok(())
    }

    // ---- types -----------------------------------------------------------

    fn type_(&mut self) -> PResult<usize> {
        let n = self.open("Type");
        self.type_base()?;
        while self.at("[") && self.at_k(1, "]") {
            self.leaf("array dimension")?;
            self.leaf("array dimension")?;
        }
        self.close(n);
        Ok(n)
    }

    fn type_base(&mut self) -> PResult<()> {
        if is_primitive(&self.tok(0).text) || self.at("void") {
            self.leaf("primitive type")?;
            return Ok(());
        }
        if self.tok(0).kind != TokKind::Ident {
            return Err(self.err_here(format!("Expected a type but found {}", self.found())));
        }
        self.leaf("type name")?;
        while self.at(".") && self.tok(1).kind == TokKind::Ident {
            self.leaf("'.'")?;
            self.leaf("type name")?;
        }
        if self.at("<") {
            self.type_args()?;
        }
        Ok(())
    }

    fn type_args(&mut self) -> PResult<()> {
        let n = self.open("TypeArgs");
        self.leaf("'<'")?;
        if !self.at(">") {
            self.type_arg()?;
            while self.at(",") {
                self.leaf("','")?;
                self.type_arg()?;
            }
        }
        self.expect(">", "'>'")?;
        self.close(n);
        Ok(())
    }

    fn type_arg(&mut self) -> PResult<()> {
        if self.at("?") {
            self.leaf("wildcard")?;
            Ok(())
        } else {
            self.type_().map(|_| ())
        }
    }

    // ---- statements ------------------------------------------------------

    fn block(&mut self) -> PResult<()> {
        let n = self.open("Block");
        self.expect("{", "'{'")?;
        while !self.at("}") && !self.at_eof() {
            self.statement()?;
        }
        self.expect("}", "'}'")?;
        self.close(n);
        Ok(())
    }

    fn statement(&mut self) -> PResult<()> {
        let text = self.tok(0).text.clone();
        if self.tok(0).kind == TokKind::Keyword
            && matches!(text.as_str(), "try" | "switch" | "synchronized" | "assert" | "case" | "default")
        {
            return Err(self.err_here(format!("'{text}' is not supported by this demo parser")));
        }
        match text.as_str() {
            "{" => self.block(),
            ";" => {
                let n = self.open("EmptyStmt");
                self.leaf("';'")?;
                self.close(n);
                Ok(())
            }
            "if" => self.if_stmt(),
            "while" => self.while_stmt(),
            "do" => self.do_stmt(),
            "for" => self.for_stmt(),
            "return" => {
                let n = self.open("ReturnStmt");
                self.leaf("keyword")?;
                if !self.at(";") {
                    self.expr()?;
                }
                self.expect(";", "';'")?;
                self.close(n);
                Ok(())
            }
            "break" | "continue" => {
                let n = self.open("JumpStmt");
                self.leaf("keyword")?;
                self.expect(";", "';'")?;
                self.close(n);
                Ok(())
            }
            "throw" => {
                let n = self.open("ThrowStmt");
                self.leaf("keyword")?;
                self.expr()?;
                self.expect(";", "';'")?;
                self.close(n);
                Ok(())
            }
            _ => {
                if self.is_local_var_decl() {
                    let n = self.open("LocalVarDecl");
                    if self.at("final") {
                        self.leaf("modifier")?;
                    }
                    self.type_()?;
                    self.declarators()?;
                    self.expect(";", "';'")?;
                    self.close(n);
                } else {
                    let n = self.open("ExprStmt");
                    self.expr()?;
                    self.expect(";", "';'")?;
                    self.close(n);
                }
                Ok(())
            }
        }
    }

    fn if_stmt(&mut self) -> PResult<()> {
        let n = self.open("IfStmt");
        self.leaf("keyword")?;
        self.expect("(", "'('")?;
        self.expr()?;
        self.expect(")", "')'")?;
        self.statement()?;
        if self.at("else") {
            self.leaf("keyword")?;
            self.statement()?;
        }
        self.close(n);
        Ok(())
    }

    fn while_stmt(&mut self) -> PResult<()> {
        let n = self.open("WhileStmt");
        self.leaf("keyword")?;
        self.expect("(", "'('")?;
        self.expr()?;
        self.expect(")", "')'")?;
        self.statement()?;
        self.close(n);
        Ok(())
    }

    fn do_stmt(&mut self) -> PResult<()> {
        let n = self.open("DoStmt");
        self.leaf("keyword")?;
        self.statement()?;
        self.expect("while", "'while'")?;
        self.expect("(", "'('")?;
        self.expr()?;
        self.expect(")", "')'")?;
        self.expect(";", "';'")?;
        self.close(n);
        Ok(())
    }

    fn expr_list(&mut self) -> PResult<()> {
        self.expr()?;
        while self.at(",") {
            self.leaf("','")?;
            self.expr()?;
        }
        Ok(())
    }

    fn for_stmt(&mut self) -> PResult<()> {
        let n = self.open("ForStmt");
        self.leaf("keyword")?;
        self.expect("(", "'('")?;
        if self.is_foreach() {
            let h = self.open("ForEachHeader");
            if self.at("final") {
                self.leaf("modifier")?;
            }
            self.type_()?;
            self.expect_ident("loop variable")?;
            self.expect(":", "':'")?;
            self.expr()?;
            self.close(h);
        } else {
            if !self.at(";") {
                let i = self.open("ForInit");
                if self.is_local_var_decl() {
                    let d = self.open("LocalVarDecl");
                    if self.at("final") {
                        self.leaf("modifier")?;
                    }
                    self.type_()?;
                    self.declarators()?;
                    self.close(d);
                } else {
                    self.expr_list()?;
                }
                self.close(i);
            }
            self.expect(";", "';'")?;
            if !self.at(";") {
                let c = self.open("ForCond");
                self.expr()?;
                self.close(c);
            }
            self.expect(";", "';'")?;
            if !self.at(")") {
                let u = self.open("ForUpdate");
                self.expr_list()?;
                self.close(u);
            }
        }
        self.expect(")", "')'")?;
        self.statement()?;
        self.close(n);
        Ok(())
    }

    // ---- expressions (Pratt / precedence climbing) -------------------------

    fn expr(&mut self) -> PResult<usize> {
        self.expr_bp(0)
    }

    fn peek_infix(&self) -> Option<Infix> {
        let t = self.tok(0);
        if t.kind != TokKind::Op && t.text != "instanceof" {
            return None;
        }
        let (text, ntok) = if t.text == ">" && self.adjacent(0) && self.at_k(1, ">") {
            if self.adjacent(1) && self.at_k(2, ">") {
                (">>>", 3)
            } else {
                (">>", 2)
            }
        } else {
            (t.text.as_str(), 1)
        };
        let (p, right, rule): (u8, bool, &'static str) = match text {
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" => (1, true, "AssignExpr"),
            "?" => (2, true, "TernaryExpr"),
            "||" => (3, false, "BinaryExpr"),
            "&&" => (4, false, "BinaryExpr"),
            "|" => (5, false, "BinaryExpr"),
            "^" => (6, false, "BinaryExpr"),
            "&" => (7, false, "BinaryExpr"),
            "==" | "!=" => (8, false, "BinaryExpr"),
            "<" | ">" | "<=" | ">=" | "instanceof" => (9, false, "BinaryExpr"),
            "<<" | ">>" | ">>>" => (10, false, "BinaryExpr"),
            "+" | "-" => (11, false, "BinaryExpr"),
            "*" | "/" | "%" => (12, false, "BinaryExpr"),
            _ => return None,
        };
        Some(Infix {
            ntok,
            lbp: p * 2,
            rbp: if right { p * 2 } else { p * 2 + 1 },
            rule,
            ternary: text == "?",
            instanceof: text == "instanceof",
        })
    }

    /// Parse an expression whose operators all bind at least as tightly as
    /// `min_bp`. Whenever an operator is found, the expression parsed so far
    /// is *wrapped* inside a new node and becomes its left operand.
    fn expr_bp(&mut self, min_bp: u8) -> PResult<usize> {
        let mut left = self.prefix()?;
        while let Some(inf) = self.peek_infix() {
            if inf.lbp < min_bp {
                break;
            }
            let op: String = (0..inf.ntok).map(|k| self.tok(k).text.clone()).collect();
            let text = format!(
                "'{op}' has binding power {} (>= {min_bp}): the expression so far becomes its left operand inside a new {}",
                inf.lbp, inf.rule
            );
            let n = self.wrap(inf.rule, left, text);
            for _ in 0..inf.ntok {
                self.leaf("operator")?;
            }
            if inf.ternary {
                self.expr_bp(0)?;
                self.expect(":", "':'")?;
                self.expr_bp(inf.rbp)?;
            } else if inf.instanceof {
                self.type_()?;
            } else {
                self.expr_bp(inf.rbp)?;
            }
            self.close(n);
            left = n;
        }
        Ok(left)
    }

    fn is_cast(&self) -> bool {
        let (a, b) = (self.tok(1), self.tok(2));
        if is_primitive(&a.text) && b.text == ")" {
            return true;
        }
        if a.kind == TokKind::Ident && b.text == ")" {
            let c = self.tok(3);
            return matches!(
                c.kind,
                TokKind::Ident | TokKind::Int | TokKind::Float | TokKind::Str | TokKind::Char
            ) || matches!(c.text.as_str(), "(" | "!" | "~" | "this" | "new" | "true" | "false" | "null");
        }
        false
    }

    fn prefix(&mut self) -> PResult<usize> {
        let text = self.tok(0).text.clone();
        let kind = self.tok(0).kind;
        if kind == TokKind::Op {
            match text.as_str() {
                "+" | "-" | "!" | "~" | "++" | "--" => {
                    let n = self.open("UnaryExpr");
                    self.leaf("prefix operator")?;
                    self.expr_bp(UNARY_BP)?;
                    self.close(n);
                    return Ok(n);
                }
                "(" => {
                    if self.is_cast() {
                        let n = self.open("CastExpr");
                        self.leaf("'('")?;
                        self.type_()?;
                        self.expect(")", "')'")?;
                        self.expr_bp(UNARY_BP)?;
                        self.close(n);
                        return Ok(n);
                    }
                    let n = self.open("ParenExpr");
                    self.leaf("'('")?;
                    self.expr()?;
                    self.expect(")", "')'")?;
                    self.close(n);
                    return self.postfix(n);
                }
                _ => {}
            }
        }
        let p = self.primary()?;
        self.postfix(p)
    }

    fn primary(&mut self) -> PResult<usize> {
        let kind = self.tok(0).kind;
        let text = self.tok(0).text.clone();
        match kind {
            TokKind::Int | TokKind::Float | TokKind::Str | TokKind::Char => {
                let n = self.open("Literal");
                self.leaf("literal")?;
                self.close(n);
                Ok(n)
            }
            TokKind::Ident => {
                let n = self.open("Name");
                self.leaf("name")?;
                self.close(n);
                Ok(n)
            }
            TokKind::Keyword => match text.as_str() {
                "true" | "false" | "null" => {
                    let n = self.open("Literal");
                    self.leaf("literal")?;
                    self.close(n);
                    Ok(n)
                }
                "this" | "super" => {
                    let n = self.open("Name");
                    self.leaf("name")?;
                    self.close(n);
                    Ok(n)
                }
                "new" => self.new_expr(),
                _ => Err(self.err_here(format!("Expected an expression but found '{text}'"))),
            },
            _ => Err(self.err_here(format!("Expected an expression but found {}", self.found()))),
        }
    }

    fn postfix(&mut self, mut p: usize) -> PResult<usize> {
        loop {
            let rule = self.rules[p];
            if self.at(".") {
                let n = self.wrap("FieldAccess", p, "'.': the expression so far becomes the target of a member access".into());
                self.leaf("'.'")?;
                self.expect_ident("member name")?;
                self.close(n);
                p = n;
            } else if self.at("(") && matches!(rule, "Name" | "FieldAccess") {
                let n = self.wrap("CallExpr", p, "'(' after a name: it becomes the callee of a call".into());
                self.arguments()?;
                self.close(n);
                p = n;
            } else if self.at("[") && matches!(rule, "Name" | "FieldAccess" | "IndexExpr" | "CallExpr") {
                let n = self.wrap("IndexExpr", p, "'[': the expression so far becomes the array being indexed".into());
                self.leaf("'['")?;
                self.expr()?;
                self.expect("]", "']'")?;
                self.close(n);
                p = n;
            } else if self.at("++") || self.at("--") {
                let n = self.wrap("PostfixExpr", p, "postfix operator: the expression so far is its operand".into());
                self.leaf("postfix operator")?;
                self.close(n);
                p = n;
            } else {
                return Ok(p);
            }
        }
    }

    fn arguments(&mut self) -> PResult<()> {
        let n = self.open("Arguments");
        self.expect("(", "'('")?;
        if !self.at(")") {
            self.expr_list()?;
        }
        self.expect(")", "')'")?;
        self.close(n);
        Ok(())
    }

    fn new_expr(&mut self) -> PResult<usize> {
        let n = self.open("NewExpr");
        self.leaf("keyword")?;
        let t = self.open("Type");
        self.type_base()?;
        self.close(t);
        if self.at("(") {
            self.arguments()?;
        } else if self.at("[") {
            while self.at("[") {
                self.leaf("'['")?;
                if !self.at("]") {
                    self.expr()?;
                }
                self.expect("]", "']'")?;
            }
            if self.at("{") {
                self.array_init()?;
            }
        } else {
            return Err(self.err_here(format!("Expected '(' or '[' after the type but found {}", self.found())));
        }
        self.close(n);
        Ok(n)
    }
}

pub fn analyze(src: &str) -> Analysis {
    match lex(src) {
        Err(e) => Analysis { tokens: vec![], comments: vec![], events: vec![], node_count: 0, error: Some(e) },
        Ok((tokens, comments)) => {
            let mut p = Parser {
                toks: tokens.clone(),
                pos: 0,
                events: Vec::new(),
                rules: Vec::new(),
                stack: Vec::new(),
            };
            let mut error = None;
            if let Err(e) = p.compilation_unit() {
                p.emit(Ev::Error, format!("Syntax error: {}", e.msg));
                error = Some(e);
            }
            Analysis { tokens, comments, events: p.events, node_count: p.rules.len(), error }
        }
    }
}

pub const SAMPLES: &[&str] = &[
    r#"public class Counter {
    private int count = 0;

    public int next(int step) {
        if (step > 0) {
            count = count + step * 2;
        }
        return count;
    }
}"#,
    r#"public class Factorial {
    static int fact(int n) {
        int result = 1;
        for (int i = 2; i <= n; i++) {
            result *= i;
        }
        return result;
    }
}"#,
    r#"class Demo {
    boolean check(int a, int b) {
        int x = a + b * 2 - (a < b ? a : b);
        return x > 10 && !(a == b) || b >= 0;
    }
}"#,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn sexp(t: &Tree, toks: &[Token], id: usize) -> String {
        let n = t.nodes[id].as_ref().unwrap();
        if let Some(k) = n.token {
            return toks[k].text.clone();
        }
        let kids: Vec<String> = n.children.iter().map(|&c| sexp(t, toks, c)).collect();
        format!("({} {})", n.rule, kids.join(" "))
    }

    fn tree_of(body: &str) -> String {
        let src = format!("class A {{ void f() {{ {body} }} }}");
        let a = analyze(&src);
        assert!(a.error.is_none(), "unexpected error for `{body}`: {:?}", a.error);
        let t = replay(&a.events, a.events.len(), a.node_count);
        assert!(t.stack.is_empty(), "rule stack should be empty after a full parse");
        sexp(&t, &a.tokens, t.root.unwrap())
    }

    #[test]
    fn samples_parse_cleanly() {
        for s in SAMPLES {
            let a = analyze(s);
            assert!(a.error.is_none(), "{:?}", a.error);
            let t = replay(&a.events, a.events.len(), a.node_count);
            assert!(t.stack.is_empty());
            assert_eq!(t.consumed, a.tokens.len() - 1, "every token is consumed");
        }
    }

    #[test]
    fn multiplication_binds_tighter() {
        let s = tree_of("x = a + b * c;");
        assert!(
            s.contains("(AssignExpr (Name x) = (BinaryExpr (Name a) + (BinaryExpr (Name b) * (Name c))))"),
            "{s}"
        );
    }

    #[test]
    fn subtraction_is_left_associative() {
        let s = tree_of("x = a - b - c;");
        assert!(s.contains("(BinaryExpr (BinaryExpr (Name a) - (Name b)) - (Name c))"), "{s}");
    }

    #[test]
    fn assignment_is_right_associative_and_ternary_works() {
        let s = tree_of("a = b = c;");
        assert!(s.contains("(AssignExpr (Name a) = (AssignExpr (Name b) = (Name c)))"), "{s}");
        let s = tree_of("x = a ? b : c;");
        assert!(s.contains("(TernaryExpr (Name a) ? (Name b) : (Name c))"), "{s}");
    }

    #[test]
    fn calls_casts_and_postfix() {
        let s = tree_of("foo.bar(1);");
        assert!(s.contains("(CallExpr (FieldAccess (Name foo) . bar)"), "{s}");
        let s = tree_of("y = (int) x * 2;");
        assert!(s.contains("(BinaryExpr (CastExpr"), "{s}");
        let s = tree_of("i++ + ++j;");
        assert!(s.contains("(BinaryExpr (PostfixExpr (Name i) ++) + (UnaryExpr ++ (Name j)))"), "{s}");
    }

    #[test]
    fn generics_and_shifts() {
        let s = tree_of("List<Map<String, Integer>> m = null; int y = x >> 2;");
        assert!(s.contains("LocalVarDecl"), "{s}");
        assert!(s.contains("(BinaryExpr (Name x) > > (Literal 2))"), "{s}");
    }

    #[test]
    fn control_flow() {
        tree_of("for (int i = 0; i < n; i++) { if (i % 2 == 0) continue; else break; }");
        tree_of("for (String s : names) { count += s.length(); }");
        tree_of("while (x > 0) x--; do { x++; } while (x < 3);");
        tree_of("int[] a = new int[5]; int[] b = {1, 2, 3}; Foo f = new Foo(1, 2);");
    }

    #[test]
    fn syntax_errors_are_reported_with_a_partial_tree() {
        let a = analyze("class A { void f() { int x = 1 } }");
        let e = a.error.clone().expect("missing ';' must be an error");
        assert!(e.msg.contains("Expected ';'"), "{}", e.msg);
        assert!(matches!(a.events.last().unwrap().ev, Ev::Error));
        let t = replay(&a.events, a.events.len(), a.node_count);
        assert!(!t.stack.is_empty(), "rules stay open at the point of the error");

        let a = analyze("class A { int f( { } }");
        assert!(a.error.is_some());
    }

    #[test]
    fn lex_errors() {
        assert!(analyze("class A { String s = \"abc; }").error.is_some());
        assert!(analyze("class A { int x = 1 # 2; }").error.is_some());
        assert!(analyze("/* never closed").error.is_some());
    }

    #[test]
    fn replay_prefixes_are_consistent() {
        let a = analyze(SAMPLES[2]);
        for count in 0..=a.events.len() {
            let t = replay(&a.events, count, a.node_count);
            // every existing node's children exist and point back to it
            for (id, n) in t.nodes.iter().enumerate() {
                if let Some(n) = n {
                    for &c in &n.children {
                        assert_eq!(t.nodes[c].as_ref().unwrap().parent, Some(id));
                    }
                }
            }
        }
    }
}
