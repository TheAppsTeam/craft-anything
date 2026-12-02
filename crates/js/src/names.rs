//! Readable names for a minified program's short local bindings, from how each is used (the idea of
//! humanify, without a model): `fetch(...)` → `response`, `.json()` → `data`, `catch (e)` →
//! `error`, an event listener's parameter → `event`, `items.map(t => …)` → `item`, `getUser()` →
//! `user`, `querySelector("#login-form")` → `loginFormEl`.
//!
//! Only bindings inside functions are renamed (never the program's own scope, whose names other
//! scripts and exports can see), never a function or class bound to the name (`.name` would change),
//! and only to a name that appears nowhere in the source, so nothing is captured or shadowed. A file
//! with direct `eval` or `with` is left alone. The renamed text must parse again or nothing changes.

use crate::lex::{TokKind, tokenize};
use crate::parse_options;
use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_semantic::{Semantic, SemanticBuilder};
use oxc_span::{GetSpan, SourceType};
use std::collections::HashSet;

/// The longest binding name treated as minified.
const SHORT: usize = 2;

/// lowerCamelCase of the words in `s` (letters and digits), or None when nothing usable is left.
fn camel(s: &str) -> Option<String> {
    let words: Vec<String> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .flat_map(|w| {
            // split camelCase too, so "LoginForm" and "login-form" read the same
            let mut parts = Vec::new();
            let mut cur = String::new();
            for ch in w.chars() {
                if ch.is_ascii_uppercase() && !cur.is_empty() && !cur.chars().last().is_some_and(|c| c.is_ascii_uppercase()) {
                    parts.push(std::mem::take(&mut cur));
                }
                cur.push(ch);
            }
            parts.push(cur);
            parts
        })
        .map(|w| w.to_ascii_lowercase())
        .collect();
    let mut out = String::new();
    for (i, w) in words.iter().take(4).enumerate() {
        if i == 0 {
            out.push_str(w);
        } else {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                out.push(f.to_ascii_uppercase());
                out.push_str(c.as_str());
            }
        }
    }
    let ok = out.len() >= 3 && out.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && !is_reserved(&out);
    ok.then_some(out)
}

fn is_reserved(w: &str) -> bool {
    matches!(
        w,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "new"
            | "null"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "let"
            | "static"
            | "implements"
            | "interface"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "await"
            | "async"
            | "arguments"
            | "eval"
            | "undefined"
            | "NaN"
            | "Infinity"
    )
}

/// `items` → `item`, `entries` → `entry`, `boxes` → `box`; None when it isn't a plural.
fn singular(w: &str) -> Option<String> {
    let w = w.trim_start_matches('_');
    if w.len() < 4 || !w.ends_with('s') || w.ends_with("ss") || w.ends_with("us") || w.ends_with("is") {
        return None;
    }
    let s = if let Some(stem) = w.strip_suffix("ies") {
        format!("{stem}y")
    } else if w.ends_with("xes") || w.ends_with("ches") || w.ends_with("shes") {
        w[..w.len() - 2].to_string()
    } else {
        w[..w.len() - 1].to_string()
    };
    camel(&s)
}

/// A name from a called function or method: `getUser` → `user`, `fetchItems` → `items`, `useRouter` → `router`.
fn from_callee(name: &str) -> Option<String> {
    for prefix in ["get", "fetch", "load", "create", "use", "make", "build", "read", "parse", "find", "compute", "select", "to"] {
        if let Some(rest) = name.strip_prefix(prefix)
            && rest.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            return camel(rest);
        }
    }
    None
}

fn string_arg<'a>(call: &'a CallExpression<'a>, i: usize) -> Option<&'a str> {
    match call.arguments.get(i)? {
        Argument::StringLiteral(s) => Some(s.value.as_str()),
        _ => None,
    }
}

fn callee_method<'a>(call: &'a CallExpression<'a>) -> Option<(&'a str, &'a Expression<'a>)> {
    match call.callee.get_inner_expression() {
        Expression::StaticMemberExpression(m) => Some((m.property.name.as_str(), &m.object)),
        _ => None,
    }
}

fn callee_name<'a>(call: &'a CallExpression<'a>) -> Option<&'a str> {
    match call.callee.get_inner_expression() {
        Expression::Identifier(id) => Some(id.name.as_str()),
        Expression::StaticMemberExpression(m) => Some(m.property.name.as_str()),
        _ => None,
    }
}

/// The name an expression's value suggests, if any.
fn from_value(e: &Expression<'_>) -> Option<String> {
    match e.get_inner_expression() {
        Expression::AwaitExpression(a) => from_value(&a.argument),
        Expression::NewExpression(n) => match n.callee.get_inner_expression() {
            Expression::Identifier(id) => match id.name.as_str() {
                "XMLHttpRequest" => Some("xhr".into()),
                "AbortController" => Some("abortController".into()),
                "URLSearchParams" => Some("searchParams".into()),
                name => camel(name),
            },
            _ => None,
        },
        Expression::CallExpression(c) => {
            if let Some((method, object)) = callee_method(c) {
                let on = |n: &str| matches!(object.get_inner_expression(), Expression::Identifier(id) if id.name == n);
                return match method {
                    "querySelector" | "getElementById" | "closest" => string_arg(c, 0).and_then(camel).map(|n| format!("{n}El")),
                    "querySelectorAll" | "getElementsByClassName" | "getElementsByTagName" => string_arg(c, 0).and_then(camel).map(|n| format!("{n}Els")),
                    "createElement" => string_arg(c, 0).and_then(camel).map(|n| format!("{n}El")),
                    "json" => Some("data".into()),
                    "text" if !on("JSON") => Some("text".into()),
                    "parse" if on("JSON") => Some("parsed".into()),
                    "stringify" if on("JSON") => Some("json".into()),
                    "keys" if on("Object") => Some("keys".into()),
                    "values" if on("Object") => Some("values".into()),
                    "entries" if on("Object") => Some("entries".into()),
                    "getItem" => string_arg(c, 0).and_then(camel),
                    "get" => string_arg(c, 0).and_then(camel),
                    "split" => Some("parts".into()),
                    "getContext" => Some("context".into()),
                    "getBoundingClientRect" => Some("rect".into()),
                    "now" if on("Date") || on("performance") => Some("now".into()),
                    m => from_callee(m),
                };
            }
            match callee_name(c)? {
                "fetch" => Some("response".into()),
                "require" => string_arg(c, 0).and_then(|s| camel(s.rsplit('/').next().unwrap_or(s))),
                "setTimeout" => Some("timeout".into()),
                "setInterval" => Some("interval".into()),
                "requestAnimationFrame" => Some("frame".into()),
                "useRef" => Some("ref".into()),
                "useContext" => Some("context".into()),
                "useMemo" => Some("memo".into()),
                n => from_callee(n),
            }
        }
        Expression::StaticMemberExpression(m) => {
            let p = m.property.name.as_str();
            (p.len() >= 3 && !matches!(p, "default" | "prototype" | "exports" | "length" | "call" | "apply" | "bind")).then(|| camel(p)).flatten()
        }
        _ => None,
    }
}

/// The name a callback's parameter gets from the call it is passed to: (the call's method or function,
/// the parameter's index, the receiver's name).
fn from_callback(method: &str, index: usize, receiver: Option<&str>, first_arg: Option<&str>) -> Option<String> {
    let each = || receiver.and_then(singular).unwrap_or_else(|| "item".into());
    match (method, index) {
        ("addEventListener" | "removeEventListener" | "on" | "once" | "off", 0) if first_arg.is_some() => Some("event".into()),
        ("map" | "forEach" | "filter" | "find" | "findIndex" | "some" | "every" | "flatMap", 0) => Some(each()),
        ("map" | "forEach" | "filter" | "find" | "findIndex" | "some" | "every" | "flatMap", 1) => Some("index".into()),
        ("reduce", 0) => Some("acc".into()),
        ("reduce", 1) => Some(each()),
        ("then", 0) => Some("result".into()),
        ("catch", 0) => Some("error".into()),
        ("Promise", 0) => Some("resolve".into()),
        ("Promise", 1) => Some("reject".into()),
        _ => None,
    }
}

/// What a binding's uses say it holds: `e.preventDefault()` → event, `r.json()` → response.
fn from_uses(sem: &Semantic<'_>, refs: &[oxc_syntax::reference::ReferenceId]) -> Option<String> {
    let mut props: HashSet<&str> = HashSet::new();
    for rid in refs {
        let node = sem.scoping().get_reference(*rid).node_id();
        if let AstKind::StaticMemberExpression(m) = sem.nodes().parent_kind(node) {
            props.insert(m.property.name.as_str());
        }
    }
    let has = |names: &[&str]| names.iter().any(|n| props.contains(n));
    if has(&["preventDefault", "stopPropagation", "currentTarget", "clientX", "touches", "keyCode"]) {
        Some("event".into())
    } else if has(&["json", "ok", "status", "headers"]) && has(&["json", "ok", "status"]) {
        Some("response".into())
    } else if has(&["message", "stack"]) {
        Some("error".into())
    } else {
        None
    }
}

/// Suggest a name for the binding declared at `decl` (its declaring node).
fn suggest(
    sem: &Semantic<'_>,
    decl: oxc_semantic::NodeId,
    sym: oxc_semantic::SymbolId,
    given: &std::collections::HashMap<oxc_semantic::SymbolId, String>,
) -> Option<String> {
    let nodes = sem.nodes();
    let mut id = decl;
    if let AstKind::BindingIdentifier(_) = nodes.kind(id) {
        id = nodes.parent_id(id);
    }
    match nodes.kind(id) {
        AstKind::VariableDeclarator(d) => {
            let init = d.init.as_ref()?;
            if matches!(
                init.get_inner_expression(),
                Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) | Expression::ClassExpression(_)
            ) {
                return None; // the function's .name comes from the binding
            }
            from_value(init).or_else(|| from_uses(sem, sem.scoping().get_resolved_reference_ids(sym)))
        }
        AstKind::CatchParameter(_) => Some("error".into()),
        AstKind::FormalParameter(_) => {
            let params_id = nodes.parent_id(id);
            let AstKind::FormalParameters(params) = nodes.kind(params_id) else { return None };
            let index = params.items.iter().position(|p| p.span == nodes.kind(id).span())?;
            let func_id = nodes.parent_id(params_id);
            let from_call = {
                let call_id = nodes.parent_id(func_id);
                match nodes.kind(call_id) {
                    AstKind::CallExpression(call) => {
                        let receiver = callee_method(call).and_then(|(_, obj)| match obj.get_inner_expression() {
                            // a receiver already renamed reads by its new name
                            Expression::Identifier(i) => Some(
                                i.reference_id
                                    .get()
                                    .and_then(|r| sem.scoping().get_reference(r).symbol_id())
                                    .and_then(|s| given.get(&s))
                                    .map_or(i.name.as_str(), String::as_str),
                            ),
                            Expression::StaticMemberExpression(m) => Some(m.property.name.as_str()),
                            _ => None,
                        });
                        callee_name(call).and_then(|m| from_callback(m, index, receiver, string_arg(call, 0)))
                    }
                    AstKind::NewExpression(n) => match n.callee.get_inner_expression() {
                        Expression::Identifier(i) if i.name == "Promise" => from_callback("Promise", index, None, None),
                        _ => None,
                    },
                    _ => None,
                }
            };
            from_uses(sem, sem.scoping().get_resolved_reference_ids(sym)).or(from_call)
        }
        _ => None,
    }
}

/// Rename the short local bindings of `src` it can name; the new text and how many were renamed.
pub fn name_bindings(src: &str, st: SourceType) -> Option<(String, usize)> {
    let alloc = Allocator::default();
    let ret = Parser::new(&alloc, src, st).with_options(parse_options()).parse();
    if ret.fatal_error || ret.diagnostics.errors().next().is_some() {
        return None;
    }
    let sem = SemanticBuilder::new().with_build_nodes(true).build(&ret.program).semantic;
    if sem.nodes().iter().any(|n| match n.kind() {
        AstKind::WithStatement(_) => true,
        AstKind::CallExpression(c) => matches!(c.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "eval"),
        _ => false,
    }) {
        return None;
    }
    let (tokens, truncated) = tokenize(src, 20_000_000);
    if truncated {
        return None;
    }
    // Every name used in the source (property names after `.` aside): a new name is none of them.
    let mut taken: HashSet<String> = HashSet::new();
    let mut prev_dot = false;
    for t in tokens.iter().filter(|t| t.kind != TokKind::Comment) {
        if t.kind == TokKind::Ident && !prev_dot {
            taken.insert(t.text.to_string());
        }
        prev_dot = t.kind == TokKind::Punct && (t.text == "." || t.text == "?.");
    }
    let mut given: std::collections::HashMap<oxc_semantic::SymbolId, String> = std::collections::HashMap::new();
    let scoping = sem.scoping();
    let root = scoping.root_scope_id();
    let mut edits: Vec<(u32, u32, String)> = Vec::new();
    let mut renamed = 0usize;
    for sym in scoping.symbol_ids() {
        let old = scoping.symbol_name(sym);
        if old.len() > SHORT || scoping.symbol_scope_id(sym) == root {
            continue;
        }
        let decl = scoping.symbol_declaration(sym);
        // only one declaration, written as a plain identifier (no destructuring shorthand, no redeclaration)
        if scoping.symbol_declarations(sym).count() != 1 {
            continue;
        }
        let Some(base) = suggest(&sem, decl, sym, &given) else { continue };
        let mut name = base.clone();
        let mut n = 2;
        while taken.contains(&name) {
            name = format!("{base}{n}");
            n += 1;
        }
        let decl_span = scoping.symbol_span(sym);
        if crate::util::slice(src, decl_span.start, decl_span.end) != old {
            continue;
        }
        // a destructured shorthand `{ a }` would need `{ a: name }`: skip those bindings
        if matches!(sem.nodes().parent_kind(decl), AstKind::BindingProperty(p) if p.shorthand) {
            continue;
        }
        let mut local = vec![(decl_span.start, decl_span.end, name.clone())];
        let mut ok = true;
        for rid in scoping.get_resolved_reference_ids(sym) {
            let node = scoping.get_reference(*rid).node_id();
            let span = sem.nodes().kind(node).span();
            let text = match sem.nodes().parent_kind(node) {
                AstKind::ObjectProperty(p) if p.shorthand => format!("{old}: {name}"),
                AstKind::AssignmentTargetPropertyIdentifier(_) => {
                    ok = false;
                    break;
                }
                _ => name.clone(),
            };
            local.push((span.start, span.end, text));
        }
        if !ok {
            continue;
        }
        taken.insert(name.clone());
        given.insert(sym, name);
        edits.extend(local);
        renamed += 1;
    }
    if renamed == 0 {
        return None;
    }
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out = String::with_capacity(src.len() + edits.len() * 6);
    let mut pos = 0usize;
    for (s, e, t) in edits {
        let (s, e) = (s as usize, e as usize);
        if s < pos || !src.is_char_boundary(s) || !src.is_char_boundary(e) {
            return None;
        }
        out.push_str(src.get(pos..s)?);
        out.push_str(&t);
        pos = e;
    }
    out.push_str(src.get(pos..)?);
    let alloc2 = Allocator::default();
    let check = Parser::new(&alloc2, &out, st).with_options(parse_options()).parse();
    (!check.fatal_error && check.diagnostics.errors().next().is_none()).then_some((out, renamed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(src: &str) -> String {
        name_bindings(src, SourceType::cjs()).map(|(s, _)| s).unwrap_or_else(|| src.to_string())
    }

    #[test]
    fn short_locals_get_names_from_their_use() {
        let out = named(
            "async function load(n){const t=await fetch(\"/api/items\"),e=await t.json();try{x(e)}catch(r){log(r.message)}\
             document.addEventListener(\"click\",function(a){a.preventDefault()});return e.items.map(function(o,i){return o.id})}",
        );
        assert!(out.contains("const response=await fetch"), "{out}");
        assert!(out.contains("data=await response.json()"), "{out}");
        assert!(out.contains("catch(error){log(error.message)}"), "{out}");
        assert!(out.contains("function(event){event.preventDefault()}"), "{out}");
        assert!(out.contains("map(function(item,index){return item.id})"), "{out}");
        assert!(out.contains("async function load(n)"), "a parameter nothing names stays: {out}");
    }

    #[test]
    fn elements_callees_and_plurals() {
        let out = named("function f(){var a=document.querySelector('#login-form'),b=getUser(),c=b.orders;c.forEach(function(d){use(d)});return [a,b]}");
        assert!(out.contains("loginFormEl=document.querySelector"), "{out}");
        assert!(out.contains("user=getUser()"), "{out}");
        assert!(out.contains("orders=user.orders"), "{out}");
        assert!(out.contains("function(order){use(order)}"), "{out}");
    }

    #[test]
    fn nothing_visible_outside_or_ambiguous_is_renamed() {
        // program scope (globals and exports), functions bound to names, names already in use, eval
        assert_eq!(named("var t=fetch('/x');"), "var t=fetch('/x');");
        let f = "function g(){const t=()=>1;return t.name}";
        assert_eq!(named(f), f);
        let taken = named("function g(response){const t=fetch('/x');return [t,response]}");
        assert!(taken.contains("response2=fetch") && taken.contains("[response2,response]"), "{taken}");
        let ev = "function g(){const t=fetch('/x');eval('t')}";
        assert_eq!(named(ev), ev);
    }

    #[test]
    fn shorthand_properties_keep_their_key() {
        let out = named("function g(){const t=fetch('/x');return {t}}");
        assert!(out.contains("return {t: response}"), "{out}");
    }
}
