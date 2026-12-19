/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;
use std::rc::Rc;

use crate::Value;
use crate::lexer::{Kind, Location, Token, lex};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Decl {
    Var,
    Let,
    Const,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FunctionKind {
    Ordinary,
    Arrow,
    Method,
    ClassMethod,
    Constructor,
}

impl FunctionKind {
    pub(crate) const fn constructible(self) -> bool {
        matches!(self, Self::Ordinary | Self::Constructor)
    }
}

#[derive(Debug)]
pub(crate) struct Function {
    pub name: String,
    pub params: Vec<Pattern>,
    pub rest: Option<Pattern>,
    pub body: Vec<Stmt>,
    pub vars: Vec<String>,
    pub kind: FunctionKind,
    // Instance fields that a class constructor defines on `this`.
    pub fields: Vec<(Expr, Option<Expr>)>,
    pub derived: bool,
}

#[derive(Debug)]
pub(crate) enum Pattern {
    // A binding name, or any assignment target in an assignment pattern.
    Target(Expr),
    Default(Box<Pattern>, Expr),
    Array(Vec<Option<Pattern>>, Option<Box<Pattern>>),
    Object(Vec<(Expr, Pattern)>, Option<Box<Pattern>>),
}

impl Pattern {
    pub(crate) fn names(&self, out: &mut Vec<String>) {
        match self {
            Self::Target(expr) => {
                if let Expression::Name(name) = &*expr.kind {
                    out.push(name.clone());
                }
            }
            Self::Default(pattern, _) => pattern.names(out),
            Self::Array(items, rest) => {
                for pattern in items.iter().flatten().chain(rest.as_deref()) {
                    pattern.names(out);
                }
            }
            Self::Object(props, rest) => {
                for pattern in props.iter().map(|(_, p)| p).chain(rest.as_deref()) {
                    pattern.names(out);
                }
            }
        }
    }
}

#[derive(Debug)]
pub(crate) enum Prop {
    Value(Expr, Expr),
    Spread(Expr),
    Get(Expr, Rc<Function>),
    Set(Expr, Rc<Function>),
    // A shorthand default, only valid once the literal becomes a pattern.
    Init(Expr, Expr),
}

#[derive(Debug)]
pub(crate) struct Class {
    pub name: String,
    pub parent: Option<Expr>,
    pub constructor: Rc<Function>,
    pub members: Vec<Member>,
}

#[derive(Debug)]
pub(crate) struct Member {
    pub key: Expr,
    pub is_static: bool,
    pub kind: MemberKind,
}

#[derive(Debug)]
pub(crate) enum MemberKind {
    Method(Rc<Function>),
    Get(Rc<Function>),
    Set(Rc<Function>),
    // Only static fields; instance fields belong to the constructor.
    Field(Option<Expr>),
}

#[derive(Debug)]
pub(crate) struct Expr {
    pub at: Location,
    pub kind: Box<Expression>,
}

#[derive(Debug)]
pub(crate) enum Item {
    Value(Expr),
    Spread(Expr),
    Hole,
}

#[derive(Debug)]
pub(crate) enum Expression {
    Literal(Value),
    Name(String),
    Array(Vec<Item>),
    Template(Vec<String>, Vec<Expr>),
    // The cooked and raw strings passed to a template tag.
    TemplateObject(Vec<String>, Vec<String>),
    Object(Vec<Prop>),
    Function(Rc<Function>),
    Class(Rc<Class>),
    Super,

    Group(Expr),
    Unary(String, Expr),
    Update(String, Expr, bool),
    Binary(String, Expr, Expr),
    Assign(String, Expr, Expr),
    Destructure(Pattern, Expr),
    Conditional(Expr, Expr, Expr),
    Member(Expr, Expr, bool),
    Call(Expr, Vec<Item>, bool),
    New(Expr, Vec<Item>),
}

#[derive(Debug)]
pub(crate) struct Stmt {
    pub at: Location,
    pub label: String,
    pub kind: Box<Statement>,
}

#[derive(Debug)]
pub(crate) enum Statement {
    Empty,
    Expr(Expr),
    Block(Vec<Stmt>),
    Declare(Decl, Vec<(Pattern, Option<Expr>)>),
    Function(Rc<Function>),
    Class(Rc<Class>),
    If(Expr, Stmt, Option<Stmt>),
    Switch(Expr, Vec<(Option<Expr>, usize)>, Vec<Stmt>),
    Loop(Option<Stmt>, Option<Expr>, Option<Expr>, Stmt, bool),
    Each(Option<Decl>, Pattern, bool, Expr, Stmt),
    Break(String),
    Continue(String),
    Return(Option<Expr>),
    Throw(Expr),
    Try(
        Vec<Stmt>,
        Option<(Option<Pattern>, Vec<Stmt>)>,
        Option<Vec<Stmt>>,
    ),
}

type Parsed<T> = Result<T, String>;

pub(crate) fn parse(file: &str, text: &str) -> Parsed<(Vec<Stmt>, Vec<String>)> {
    let tokens = lex(file, text)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        depth: 0,
        functions: 0,
        vars: Vec::new(),
    };
    let mut body = Vec::new();
    while parser.token().kind != Kind::End {
        body.push(parser.statement()?);
    }
    check_declarations(&body, &parser.vars)?;
    Ok((body, parser.vars))
}

// A var nested in a block is hoisted to its function but cannot cross a
// conflicting lexical declaration. Check this once, even for untaken branches.
fn check_declarations(body: &[Stmt], vars: &[String]) -> Parsed<()> {
    let mut lexical = HashSet::new();
    let mut other: HashSet<&str> = vars.iter().map(String::as_str).collect();
    for stmt in body {
        if let Statement::Function(code) = &*stmt.kind {
            other.insert(&code.name);
        }
    }
    for stmt in body {
        let mut names = Vec::new();
        match &*stmt.kind {
            Statement::Declare(Decl::Let | Decl::Const, decls) => {
                for (pattern, _) in decls {
                    pattern.names(&mut names);
                }
            }
            Statement::Class(class) => names.push(class.name.clone()),
            _ => {}
        }
        for name in names {
            if other.contains(name.as_str()) || !lexical.insert(name.clone()) {
                return Err(format!(
                    "SyntaxError: duplicate binding {name} at {}",
                    stmt.at
                ));
            }
        }
    }
    Ok(())
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    functions: usize,
    vars: Vec<String>,
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn at(&self) -> Location {
        self.token().at.clone()
    }
    fn op(&self) -> &str {
        match self.token().kind {
            Kind::Word | Kind::Symbol => &self.token().text,
            _ => "",
        }
    }
    fn newline(&self) -> bool {
        self.pos > 0 && self.token().at.line > self.tokens[self.pos - 1].at.line
    }
    fn error<T>(&self, message: &str) -> Parsed<T> {
        Err(format!("SyntaxError: {message} at {}", self.at()))
    }
    fn next(&mut self) -> String {
        let text = self.token().text.clone();
        if self.token().kind != Kind::End {
            self.pos += 1;
        }
        text
    }
    fn eat(&mut self, op: &str) -> bool {
        if self.op() != op {
            return false;
        }
        self.next();
        true
    }
    fn expect(&mut self, op: &str) -> Parsed<()> {
        if !self.eat(op) {
            return self.error(&format!("expected '{op}'"));
        }
        Ok(())
    }
    fn name(&mut self) -> Parsed<String> {
        if self.token().kind != Kind::Word {
            return self.error("expected name");
        }
        Ok(self.next())
    }
    fn reserved(word: &str) -> bool {
        matches!(
            word,
            "this"
                | "null"
                | "true"
                | "false"
                | "if"
                | "else"
                | "while"
                | "for"
                | "const"
                | "let"
                | "var"
                | "function"
                | "class"
                | "return"
                | "throw"
                | "new"
                | "switch"
                | "case"
                | "break"
                | "continue"
                | "try"
                | "catch"
                | "finally"
                | "import"
                | "export"
                | "super"
                | "do"
                | "default"
                | "in"
                | "instanceof"
                | "with"
                | "extends"
                | "enum"
                | "await"
                | "delete"
                | "void"
                | "typeof"
                | "debugger"
        )
    }
    fn binding(&mut self) -> Parsed<String> {
        if Self::reserved(self.op()) {
            return self.error("expected binding name");
        }
        self.name()
    }
    fn semi(&mut self) -> Parsed<()> {
        if self.eat(";") || self.newline() || self.op() == "}" || self.token().kind == Kind::End {
            Ok(())
        } else {
            self.error("expected semicolon or newline")
        }
    }
    fn block(&mut self) -> Parsed<Vec<Stmt>> {
        self.expect("{")?;
        let start = self.vars.len();
        let mut nodes = Vec::new();
        while !self.eat("}") {
            nodes.push(self.statement()?);
        }
        check_declarations(&nodes, &self.vars[start..])?;
        Ok(nodes)
    }
    fn condition(&mut self) -> Parsed<Expr> {
        self.expect("(")?;
        let expr = self.expr(1)?;
        self.expect(")")?;
        Ok(expr)
    }

    fn decl(&mut self) -> Option<Decl> {
        let kind = match self.op() {
            "var" => Decl::Var,
            "let" => Decl::Let,
            "const" => Decl::Const,
            _ => return None,
        };
        self.next();
        Some(kind)
    }

    fn declarations(&mut self, kind: Decl, first: Option<Pattern>) -> Parsed<Statement> {
        let mut decls = Vec::new();
        let mut first = first;
        loop {
            let pattern = match first.take() {
                Some(pattern) => pattern,
                None => self.pattern()?,
            };
            let value = if self.eat("=") {
                Some(self.expr(2)?)
            } else if kind == Decl::Const {
                return self.error("const requires an initializer");
            } else if !matches!(pattern, Pattern::Target(_)) {
                return self.error("destructuring requires an initializer");
            } else {
                None
            };
            if kind == Decl::Var {
                pattern.names(&mut self.vars);
            }
            decls.push((pattern, value));
            if !self.eat(",") {
                break;
            }
        }
        Ok(Statement::Declare(kind, decls))
    }

    // A binding name or a nested array or object pattern.
    fn pattern(&mut self) -> Parsed<Pattern> {
        let at = self.at();
        if self.eat("[") {
            let mut items = Vec::new();
            let mut rest = None;
            while !self.eat("]") {
                if self.eat(",") {
                    items.push(None);
                    continue;
                }
                if self.eat("...") {
                    rest = Some(Box::new(self.pattern()?));
                    self.expect("]")?;
                    break;
                }
                items.push(Some(self.element()?));
                if !self.eat(",") {
                    self.expect("]")?;
                    break;
                }
            }
            return Ok(Pattern::Array(items, rest));
        }
        if self.eat("{") {
            let mut props = Vec::new();
            let mut rest = None;
            while !self.eat("}") {
                if self.eat("...") {
                    let at = self.at();
                    rest = Some(Box::new(Pattern::Target(Expr::new(
                        at,
                        Expression::Name(self.binding()?),
                    ))));
                    self.expect("}")?;
                    break;
                }
                let at = self.at();
                let (key, name) = self.property_key()?;
                let value = if self.eat(":") {
                    self.element()?
                } else {
                    let Some(name) = name.filter(|name| !Self::reserved(name)) else {
                        return self.error("expected ':'");
                    };
                    let target = Pattern::Target(Expr::new(at, Expression::Name(name)));
                    if self.eat("=") {
                        Pattern::Default(Box::new(target), self.expr(2)?)
                    } else {
                        target
                    }
                };
                props.push((key, value));
                if !self.eat(",") {
                    self.expect("}")?;
                    break;
                }
            }
            return Ok(Pattern::Object(props, rest));
        }
        Ok(Pattern::Target(Expr::new(
            at,
            Expression::Name(self.binding()?),
        )))
    }

    fn element(&mut self) -> Parsed<Pattern> {
        let pattern = self.pattern()?;
        Ok(if self.eat("=") {
            Pattern::Default(Box::new(pattern), self.expr(2)?)
        } else {
            pattern
        })
    }

    fn statement(&mut self) -> Parsed<Stmt> {
        self.depth += 1;
        if self.depth > 48 {
            return self.error("nesting limit");
        }
        let at = self.at();
        let label = if self.token().kind == Kind::Word
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| t.kind == Kind::Symbol && t.text == ":")
        {
            let label = self.next();
            self.next();
            label
        } else {
            String::new()
        };
        let kind = self.statement_kind()?;
        self.depth -= 1;
        Ok(Stmt {
            at,
            label,
            kind: Box::new(kind),
        })
    }

    fn statement_kind(&mut self) -> Parsed<Statement> {
        use Statement as S;
        if let Some(kind) = self.decl() {
            let stmt = self.declarations(kind, None)?;
            self.semi()?;
            return Ok(stmt);
        }
        let stmt = match self.op() {
            ";" => {
                self.next();
                S::Empty
            }
            "{" => S::Block(self.block()?),
            "function" => {
                self.next();
                let name = self.binding()?;
                S::Function(self.function(name, FunctionKind::Ordinary)?)
            }
            "class" => {
                self.next();
                let name = self.binding()?;
                S::Class(self.class(name)?)
            }
            "if" => {
                self.next();
                let test = self.condition()?;
                let yes = self.statement()?;
                let no = if self.eat("else") {
                    Some(self.statement()?)
                } else {
                    None
                };
                S::If(test, yes, no)
            }
            "switch" => {
                self.next();
                let value = self.condition()?;
                self.expect("{")?;
                let start = self.vars.len();
                let mut cases = Vec::new();
                let mut nodes = Vec::new();
                let mut default = false;
                while !self.eat("}") {
                    let test = if self.eat("case") {
                        Some(self.expr(1)?)
                    } else if !default && self.eat("default") {
                        default = true;
                        None
                    } else {
                        return self.error("expected case or default");
                    };
                    self.expect(":")?;
                    cases.push((test, nodes.len()));
                    while !matches!(self.op(), "case" | "default" | "}") {
                        nodes.push(self.statement()?);
                    }
                }
                check_declarations(&nodes, &self.vars[start..])?;
                S::Switch(value, cases, nodes)
            }
            "while" => {
                self.next();
                S::Loop(
                    None,
                    Some(self.condition()?),
                    None,
                    self.statement()?,
                    false,
                )
            }
            "do" => {
                self.next();
                let body = self.statement()?;
                self.expect("while")?;
                let test = self.condition()?;
                self.eat(";");
                S::Loop(None, Some(test), None, body, true)
            }
            "for" => return self.for_loop(),
            "break" | "continue" => {
                let op = self.next();
                let label = if !self.newline() && self.token().kind == Kind::Word {
                    self.next()
                } else {
                    String::new()
                };
                self.semi()?;
                if op == "break" {
                    S::Break(label)
                } else {
                    S::Continue(label)
                }
            }
            "return" => {
                if self.functions == 0 {
                    return self.error("return outside function");
                }
                self.next();
                let expr = if self.newline()
                    || matches!(self.op(), ";" | "}")
                    || self.token().kind == Kind::End
                {
                    None
                } else {
                    Some(self.expr(1)?)
                };
                self.semi()?;
                S::Return(expr)
            }
            "throw" => {
                self.next();
                if self.newline() {
                    return self.error("newline after throw");
                }
                let expr = self.expr(1)?;
                self.semi()?;
                S::Throw(expr)
            }
            "try" => {
                self.next();
                let body = self.block()?;
                let catch = if self.eat("catch") {
                    let binding = if self.eat("(") {
                        let pattern = self.pattern()?;
                        self.expect(")")?;
                        Some(pattern)
                    } else {
                        None
                    };
                    Some((binding, self.block()?))
                } else {
                    None
                };
                let finally = if self.eat("finally") {
                    Some(self.block()?)
                } else {
                    None
                };
                if catch.is_none() && finally.is_none() {
                    return self.error("expected catch or finally");
                }
                S::Try(body, catch, finally)
            }
            _ => {
                let expr = self.expr(1)?;
                self.semi()?;
                S::Expr(expr)
            }
        };
        Ok(stmt)
    }

    fn for_loop(&mut self) -> Parsed<Statement> {
        self.next();
        self.expect("(")?;
        let at = self.at();
        let init = if let Some(kind) = self.decl() {
            let pattern = self.pattern()?;
            if matches!(self.op(), "in" | "of") {
                return self.each(Some(kind), pattern);
            }
            Some(self.declarations(kind, Some(pattern))?)
        } else if self.op() == ";" {
            None
        } else {
            // A target or pattern before `in` or `of`, otherwise an initializer.
            let start = self.pos;
            let target = self.expr(11)?;
            if matches!(self.op(), "in" | "of") {
                return self.each(None, target.into_pattern()?);
            }
            self.pos = start;
            Some(Statement::Expr(self.expr(1)?))
        };
        let init = init.map(|kind| Stmt {
            at,
            label: String::new(),
            kind: Box::new(kind),
        });
        self.expect(";")?;
        let test = if self.op() == ";" {
            None
        } else {
            Some(self.expr(1)?)
        };
        self.expect(";")?;
        let update = if self.op() == ")" {
            None
        } else {
            Some(self.expr(1)?)
        };
        self.expect(")")?;
        Ok(Statement::Loop(
            init,
            test,
            update,
            self.statement()?,
            false,
        ))
    }

    fn each(&mut self, decl: Option<Decl>, pattern: Pattern) -> Parsed<Statement> {
        if decl == Some(Decl::Var) {
            pattern.names(&mut self.vars);
        }
        let of = self.next() == "of";
        let iterable = self.expr(1)?;
        self.expect(")")?;
        Ok(Statement::Each(
            decl,
            pattern,
            of,
            iterable,
            self.statement()?,
        ))
    }

    fn function(&mut self, name: String, kind: FunctionKind) -> Parsed<Rc<Function>> {
        self.function_code(name, kind).map(Rc::new)
    }

    fn function_code(&mut self, name: String, kind: FunctionKind) -> Parsed<Function> {
        let arrow = kind == FunctionKind::Arrow;
        let mut params = Vec::new();
        let mut rest = None;
        if arrow && self.op() != "(" {
            let at = self.at();
            params.push(Pattern::Target(Expr::new(
                at,
                Expression::Name(self.binding()?),
            )));
        } else {
            self.expect("(")?;
            while !self.eat(")") {
                if self.eat("...") {
                    rest = Some(self.pattern()?);
                    self.expect(")")?;
                    break;
                }
                params.push(self.element()?);
                if !self.eat(",") {
                    self.expect(")")?;
                    break;
                }
            }
        }
        if arrow {
            self.expect("=>")?;
        }
        let mut names = Vec::new();
        for param in params.iter().chain(rest.iter()) {
            param.names(&mut names);
        }
        let mut seen = HashSet::new();
        if !names.iter().all(|name| seen.insert(name)) {
            return self.error("duplicate parameter");
        }
        let outer = std::mem::take(&mut self.vars);
        self.functions += 1;
        let body = if arrow && self.op() != "{" {
            vec![Stmt {
                at: self.at(),
                label: String::new(),
                kind: Box::new(Statement::Return(Some(self.expr(2)?))),
            }]
        } else {
            self.block()?
        };
        self.functions -= 1;
        let vars = std::mem::replace(&mut self.vars, outer);
        Ok(Function {
            name,
            params,
            rest,
            body,
            vars,
            kind,
            fields: Vec::new(),
            derived: false,
        })
    }

    // Consume a modifier such as `static`, `get` or `set` unless the word is
    // itself the member name.
    fn modifier(&mut self, word: &str) -> bool {
        if self.op() != word {
            return false;
        }
        let Some(next) = self.tokens.get(self.pos + 1) else {
            return false;
        };
        if next.kind == Kind::End
            || (next.kind == Kind::Symbol
                && matches!(next.text.as_str(), ":" | "(" | "," | "}" | "=" | ";"))
        {
            return false;
        }
        self.next();
        true
    }

    fn accessor(&mut self) -> Option<bool> {
        if self.modifier("get") {
            Some(true)
        } else if self.modifier("set") {
            Some(false)
        } else {
            None
        }
    }

    // Return a property key and, for an identifier, its name.
    fn property_key(&mut self) -> Parsed<(Expr, Option<String>)> {
        let at = self.at();
        if self.eat("[") {
            let key = self.expr(2)?;
            self.expect("]")?;
            return Ok((key, None));
        }
        let (name, word) = match self.token().kind {
            Kind::Word => (self.token().text.clone(), true),
            Kind::String => (self.token().text.clone(), false),
            Kind::Number(n) => (Value::from(n).js_string(), false),
            _ => return self.error("expected property name"),
        };
        self.next();
        Ok((
            Expr::new(at, Expression::Literal(name.clone().into())),
            word.then_some(name),
        ))
    }

    fn class(&mut self, name: String) -> Parsed<Rc<Class>> {
        let at = self.at();
        let parent = if self.eat("extends") {
            Some(self.expr(17)?)
        } else {
            None
        };
        self.expect("{")?;
        let mut constructor = None;
        let mut members = Vec::new();
        let mut fields = Vec::new();
        while !self.eat("}") {
            if self.eat(";") {
                continue;
            }
            let is_static = self.modifier("static");
            let accessor = self.accessor();
            let (key, key_name) = self.property_key()?;
            let method = key_name.clone().unwrap_or_default();
            if accessor.is_none() && self.op() != "(" {
                let value = if self.eat("=") {
                    Some(self.expr(2)?)
                } else {
                    None
                };
                self.semi()?;
                if is_static {
                    members.push(Member {
                        key,
                        is_static,
                        kind: MemberKind::Field(value),
                    });
                } else {
                    fields.push((key, value));
                }
                continue;
            }
            if !is_static && accessor.is_none() && method == "constructor" {
                if constructor.is_some() {
                    return self.error("duplicate constructor");
                }
                constructor = Some(self.function_code(method, FunctionKind::Constructor)?);
                continue;
            }
            let f = self.function(method, FunctionKind::ClassMethod)?;
            let kind = match accessor {
                Some(true) => MemberKind::Get(f),
                Some(false) => MemberKind::Set(f),
                None => MemberKind::Method(f),
            };
            members.push(Member {
                key,
                is_static,
                kind,
            });
        }
        let derived = parent.is_some();
        let mut constructor = constructor.unwrap_or_else(|| {
            // A derived class forwards its arguments to the parent constructor.
            let body = if derived {
                let call = Expression::Call(
                    Expr::new(at.clone(), Expression::Super),
                    vec![Item::Spread(Expr::new(
                        at.clone(),
                        Expression::Name("arguments".into()),
                    ))],
                    false,
                );
                vec![Stmt {
                    at: at.clone(),
                    label: String::new(),
                    kind: Box::new(Statement::Expr(Expr::new(at.clone(), call))),
                }]
            } else {
                Vec::new()
            };
            Function {
                name: String::new(),
                params: Vec::new(),
                rest: None,
                body,
                vars: Vec::new(),
                kind: FunctionKind::Constructor,
                fields: Vec::new(),
                derived: false,
            }
        });
        constructor.name.clone_from(&name);
        constructor.fields = fields;
        constructor.derived = derived;
        Ok(Rc::new(Class {
            name,
            parent,
            constructor: Rc::new(constructor),
            members,
        }))
    }

    // Parse a template into its cooked and raw strings and substitutions.
    fn template(&mut self) -> Parsed<(Vec<String>, Vec<String>, Vec<Expr>)> {
        let mut cooked = Vec::new();
        let mut raw = Vec::new();
        let mut values = Vec::new();
        loop {
            let kind = self.token().kind.clone();
            raw.push(self.token().raw.clone().unwrap_or_default());
            cooked.push(self.next());
            match kind {
                Kind::TemplateString | Kind::TemplateEnd => break,
                _ => values.push(self.expr(1)?),
            }
            if !matches!(self.token().kind, Kind::Template | Kind::TemplateEnd) {
                return self.error("unfinished template");
            }
        }
        Ok((cooked, raw, values))
    }

    fn is_arrow(&self) -> bool {
        let mut depth = 0;
        for (i, t) in self.tokens.iter().enumerate().skip(self.pos) {
            if t.kind == Kind::Symbol {
                if t.text == "(" {
                    depth += 1;
                }
                if t.text == ")" {
                    depth -= 1;
                }
            }
            if depth == 0 {
                return self.tokens.get(i + 1).is_some_and(|next| {
                    next.kind == Kind::Symbol && next.text == "=>" && t.at.line == next.at.line
                });
            }
        }
        false
    }

    fn list(&mut self, end: &str) -> Parsed<Vec<Item>> {
        let mut items = Vec::new();
        while !self.eat(end) {
            if end == "]" && self.eat(",") {
                items.push(Item::Hole);
                continue;
            }
            items.push(if self.eat("...") {
                Item::Spread(self.expr(2)?)
            } else {
                Item::Value(self.expr(2)?)
            });
            if !self.eat(",") {
                self.expect(end)?;
                break;
            }
        }
        Ok(items)
    }

    fn object(&mut self) -> Parsed<Expression> {
        let mut props = Vec::new();
        while !self.eat("}") {
            let at = self.at();
            if self.eat("...") {
                props.push(Prop::Spread(self.expr(2)?));
            } else if let Some(get) = self.accessor() {
                let (key, name) = self.property_key()?;
                let f = self.function(name.unwrap_or_default(), FunctionKind::Method)?;
                props.push(if get {
                    Prop::Get(key, f)
                } else {
                    Prop::Set(key, f)
                });
            } else {
                let (key, name) = self.property_key()?;
                if self.eat(":") {
                    props.push(Prop::Value(key, self.expr(2)?));
                } else if self.op() == "(" {
                    let f = self.function(name.unwrap_or_default(), FunctionKind::Method)?;
                    props.push(Prop::Value(key, Expr::new(at, Expression::Function(f))));
                } else {
                    let Some(name) =
                        name.filter(|name| !Self::reserved(name) && !name.starts_with('#'))
                    else {
                        return self.error("expected ':'");
                    };
                    let value = Expr::new(at, Expression::Name(name));
                    props.push(if self.eat("=") {
                        Prop::Init(value, self.expr(2)?)
                    } else {
                        Prop::Value(key, value)
                    });
                }
            }
            if !self.eat(",") {
                self.expect("}")?;
                break;
            }
        }
        Ok(Expression::Object(props))
    }

    fn primary(&mut self) -> Parsed<Expression> {
        use Expression as E;
        let at = self.at();
        match self.token().kind {
            Kind::Number(n) => {
                self.next();
                return Ok(E::Literal(n.into()));
            }
            Kind::String => return Ok(E::Literal(self.next().into())),
            Kind::TemplateString | Kind::TemplateHead => {
                let (strings, _, values) = self.template()?;
                return Ok(E::Template(strings, values));
            }
            Kind::End | Kind::Template | Kind::TemplateEnd => {
                return self.error("expected expression");
            }
            Kind::Word | Kind::Symbol => {}
        }
        if (self.op() == "(" || self.token().kind == Kind::Word) && self.is_arrow() {
            return Ok(E::Function(
                self.function(String::new(), FunctionKind::Arrow)?,
            ));
        }
        let word = self.token().kind == Kind::Word;
        let token = self.next();
        Ok(match token.as_str() {
            "true" | "false" => E::Literal((token == "true").into()),
            "null" => E::Literal(Value::Null),
            "(" => {
                let value = self.expr(1)?;
                self.expect(")")?;
                E::Group(value)
            }
            "[" => E::Array(self.list("]")?),
            "{" => self.object()?,
            "function" => {
                let name = if self.op() == "(" {
                    String::new()
                } else {
                    self.name()?
                };
                E::Function(self.function(name, FunctionKind::Ordinary)?)
            }
            "new" => {
                let ctor = self.expr(18)?;
                let args = if self.eat("(") {
                    self.list(")")?
                } else {
                    Vec::new()
                };
                E::New(ctor, args)
            }
            "class" => {
                let name = if matches!(self.op(), "{" | "extends") {
                    String::new()
                } else {
                    self.binding()?
                };
                E::Class(self.class(name)?)
            }
            "super" if matches!(self.op(), "(" | "." | "[") => E::Super,
            "!" | "~" | "-" | "+" | "typeof" | "void" | "delete" => E::Unary(token, self.expr(16)?),
            "++" | "--" => {
                let target = self.expr(16)?;
                target.check_target()?;
                E::Update(token, target, false)
            }
            "this" => E::Name(token),
            _ if word && !Self::reserved(&token) => E::Name(token),
            _ => return Err(format!("SyntaxError: unexpected '{token}' at {at}")),
        })
    }

    fn expr(&mut self, min: u8) -> Parsed<Expr> {
        use Expression as E;
        self.depth += 1;
        if self.depth > 48 {
            return self.error("expression nesting limit");
        }
        let mut lhs = Expr::new(self.at(), self.primary()?);
        let mut steps = 0;
        loop {
            if matches!(self.token().kind, Kind::TemplateHead | Kind::TemplateString) {
                // A tagged template calls its tag with the strings and values.
                let at = lhs.at.clone();
                let (cooked, raw, values) = self.template()?;
                let strings = Expr::new(at.clone(), E::TemplateObject(cooked, raw));
                let args = std::iter::once(strings)
                    .chain(values)
                    .map(Item::Value)
                    .collect();
                lhs = Expr::new(at, E::Call(lhs, args, false));
                continue;
            }
            let prec = match self.op() {
                "," => 1,
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "<<=" | ">>=" | ">>>=" | "&="
                | "|=" | "^=" | "&&=" | "||=" | "??=" => 2,
                "?" => 3,
                "||" | "??" => 4,
                "&&" => 5,
                "|" => 6,
                "^" => 7,
                "&" => 8,
                "==" | "!=" | "===" | "!==" => 9,
                "<" | ">" | "<=" | ">=" | "instanceof" | "in" => 10,
                "<<" | ">>" | ">>>" => 11,
                "+" | "-" => 12,
                "*" | "/" | "%" => 13,
                "**" => 14,
                "++" | "--" if !self.newline() => 16,
                "(" => 17,
                "." | "[" | "?." => 18,
                _ => break,
            };
            if prec < min {
                break;
            }
            steps += 1;
            if steps > 96 {
                return self.error("expression too long");
            }
            let at = lhs.at.clone();
            let op = self.next();
            let pattern = op == "=" && matches!(*lhs.kind, E::Array(_) | E::Object(_));
            if matches!(prec, 2 | 16) && !pattern {
                lhs.check_target()?;
            }
            let kind = match prec {
                2 if pattern => E::Destructure(lhs.into_pattern()?, self.expr(prec)?),
                2 => E::Assign(op, lhs, self.expr(prec)?),
                3 => {
                    let yes = self.expr(2)?;
                    self.expect(":")?;
                    E::Conditional(lhs, yes, self.expr(2)?)
                }
                16 => E::Update(op, lhs, true),
                17 => E::Call(lhs, self.list(")")?, false),
                18 => {
                    let optional = op == "?.";
                    if optional && self.eat("(") {
                        E::Call(lhs, self.list(")")?, true)
                    } else {
                        let key = if op == "[" || (optional && self.eat("[")) {
                            let key = self.expr(1)?;
                            self.expect("]")?;
                            key
                        } else {
                            Expr::new(self.at(), E::Literal(self.name()?.into()))
                        };
                        E::Member(lhs, key, optional)
                    }
                }
                _ => {
                    if op == "**" && matches!(*lhs.kind, E::Unary(..)) {
                        return self.error("parenthesize unary expression before '**'");
                    }
                    let rhs = self.expr(if prec == 14 { prec } else { prec + 1 })?;
                    if lhs.mixes_coalescing(&op) || rhs.mixes_coalescing(&op) {
                        return self.error("parenthesize '??' when mixing with '&&' or '||'");
                    }
                    E::Binary(op, lhs, rhs)
                }
            };
            lhs = Expr::new(at, kind);
        }
        self.depth -= 1;
        Ok(lhs)
    }
}

impl Expr {
    // Source-like text for an expression in error messages.
    pub(crate) fn describe(&self) -> String {
        match &*self.kind {
            Expression::Name(name) => name.clone(),
            Expression::Super => "super".into(),
            Expression::Group(inner) => inner.describe(),
            Expression::Literal(Value::String(s)) => format!("{s:?}"),
            Expression::Literal(value) => value.js_string(),
            Expression::Member(base, key, optional) => {
                let dot = if *optional { "?." } else { "." };
                match &*key.kind {
                    Expression::Literal(Value::String(name))
                        if name.chars().next().is_some_and(|c| !c.is_ascii_digit())
                            && name
                                .chars()
                                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#')) =>
                    {
                        format!("{}{dot}{name}", base.describe())
                    }
                    Expression::Literal(Value::String(name)) => {
                        format!("{}[{name:?}]", base.describe())
                    }
                    Expression::Literal(key) => format!("{}[{}]", base.describe(), key.js_string()),
                    _ => format!("{}[...]", base.describe()),
                }
            }
            Expression::Call(callee, ..) => format!("{}(...)", callee.describe()),
            _ => "expression".into(),
        }
    }

    pub(crate) fn ungrouped(&self) -> &Self {
        let mut expr = self;
        while let Expression::Group(inner) = &*expr.kind {
            expr = inner;
        }
        expr
    }

    fn mixes_coalescing(&self, op: &str) -> bool {
        let Expression::Binary(inner, _, _) = &*self.kind else {
            return false;
        };
        matches!(
            (op, inner.as_str()),
            ("??", "&&" | "||") | ("&&" | "||", "??")
        )
    }

    // Reinterpret an array or object literal as an assignment pattern.
    fn into_pattern(self) -> Parsed<Pattern> {
        let at = self.at;
        let invalid = || Err(format!("SyntaxError: invalid destructuring target at {at}"));
        match *self.kind {
            Expression::Array(items) => {
                let count = items.len();
                let mut elements = Vec::new();
                let mut rest = None;
                for (i, item) in items.into_iter().enumerate() {
                    match item {
                        Item::Hole => elements.push(None),
                        Item::Value(expr) => elements.push(Some(expr.into_element()?)),
                        Item::Spread(expr) if i + 1 == count => {
                            rest = Some(Box::new(expr.into_pattern()?));
                        }
                        Item::Spread(_) => return invalid(),
                    }
                }
                Ok(Pattern::Array(elements, rest))
            }
            Expression::Object(props) => {
                let count = props.len();
                let mut out = Vec::new();
                let mut rest = None;
                for (i, prop) in props.into_iter().enumerate() {
                    match prop {
                        Prop::Value(key, value) => out.push((key, value.into_element()?)),
                        Prop::Init(target, default) => {
                            let Expression::Name(name) = &*target.kind else {
                                return invalid();
                            };
                            let key = Self::new(
                                target.at.clone(),
                                Expression::Literal(name.clone().into()),
                            );
                            out.push((
                                key,
                                Pattern::Default(Box::new(Pattern::Target(target)), default),
                            ));
                        }
                        Prop::Spread(expr) if i + 1 == count => {
                            rest = Some(Box::new(expr.into_pattern()?));
                        }
                        _ => return invalid(),
                    }
                }
                Ok(Pattern::Object(out, rest))
            }
            kind => {
                let expr = Self::new(at, kind);
                expr.check_target()?;
                Ok(Pattern::Target(expr))
            }
        }
    }

    fn into_element(self) -> Parsed<Pattern> {
        match *self.kind {
            Expression::Assign(op, target, default) if op == "=" => {
                Ok(Pattern::Default(Box::new(target.into_pattern()?), default))
            }
            Expression::Destructure(pattern, default) => {
                Ok(Pattern::Default(Box::new(pattern), default))
            }
            kind => Self::new(self.at, kind).into_pattern(),
        }
    }

    fn check_target(&self) -> Parsed<()> {
        use Expression as E;
        match &*self.kind {
            E::Name(name) if name != "this" => return Ok(()),
            E::Group(inner) => return inner.check_target(),
            E::Member(base, _, false) => {
                // Optional chains cannot be assigned to. Parentheses end a chain.
                let mut head = base;
                while let E::Member(next, _, optional) | E::Call(next, _, optional) = &*head.kind {
                    if *optional {
                        return Err(format!(
                            "SyntaxError: invalid optional assignment at {}",
                            self.at
                        ));
                    }
                    head = next;
                }
                return Ok(());
            }
            _ => {}
        }
        Err(format!(
            "SyntaxError: invalid assignment target at {}",
            self.at
        ))
    }

    fn new(at: Location, kind: Expression) -> Self {
        Self {
            at,
            kind: Box::new(kind),
        }
    }
}
