//! Keep only names and source coordinates. No source text or syntax tree
//! survives a parse. An enclosing callable is our unit of impact.
use super::*;
use tree_sitter::{Node, ParseOptions, Parser};

pub(super) fn language(path: &Path) -> Option<tree_sitter::Language> {
    Some(match path.extension()?.to_str()? {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "ts" | "mts" | "cts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        // The TSX grammar also reads JavaScript, so one large table serves both.
        "tsx" | "js" | "jsx" | "mjs" | "cjs" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "py" | "pyi" => tree_sitter_python::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        _ => return None,
    })
}

fn declaration(node: Node<'_>) -> Option<(&'static str, Node<'_>)> {
    let kind = match node.kind() {
        "function_item"
        | "function_definition"
        | "function_declaration"
        | "function_signature_item"
        | "method_definition"
        | "method_declaration"
        | "method_signature"
        | "generator_function_declaration" => "function",
        "variable_declarator"
            if node.child_by_field_name("value").is_some_and(|v| {
                matches!(
                    v.kind(),
                    "arrow_function" | "function_expression" | "generator_function"
                )
            }) =>
        {
            "function"
        }
        "variable_declarator"
            if node
                .parent()
                .and_then(|p| p.child(0))
                .is_some_and(|k| k.kind() == "const") =>
        {
            "constant"
        }
        "class_declaration" | "class_definition" | "abstract_class_declaration" => "class",
        "type_spec" | "type_alias_declaration" | "type_item" => "type",
        "struct_item" => "struct",
        "enum_declaration" | "enum_item" => "enum",
        "trait_item" => "trait",
        "interface_declaration" => "interface",
        "const_item" | "static_item" => "constant",
        "mod_item" => "module",
        _ => return None,
    };
    Some((kind, node.child_by_field_name("name")?))
}

// Only the final identifier in obj.method(), pkg::func::<T>() or f() is
// the call target. In particular don't turn make().run() into two run calls.
fn target(node: Node<'_>) -> Option<Node<'_>> {
    let mut callee = match node.kind() {
        "call" | "call_expression" => node.child_by_field_name("function")?,
        "new_expression" => node.child_by_field_name("constructor")?,
        _ => return None,
    };
    for _ in 0..12 {
        let field = match callee.kind() {
            "generic_function" => "function",
            "scoped_identifier" => "name",
            "member_expression" => "property",
            "field_expression" | "selector_expression" => "field",
            "attribute" => "attribute",
            "identifier" | "field_identifier" | "property_identifier" => return Some(callee),
            _ => return None,
        };
        callee = callee.child_by_field_name(field)?;
    }
    None
}

fn test_file(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.iter()
        .any(|c| matches!(c.to_str(), Some("tests" | "test" | "__tests__")))
        || name.starts_with("test_")
        || name.ends_with("_test.go")
        || name.ends_with("_test.py")
        || name == "tests.rs"
        || name.contains(".test.")
        || name.contains(".spec.")
}

fn test_decl(node: Node<'_>, source: &[u8], name: &str) -> bool {
    name.starts_with("test_")
        // TestCart, but not Testimonial.
        || name
            .strip_prefix("Test")
            .is_some_and(|rest| !rest.starts_with(char::is_lowercase))
        || (node.kind() == "mod_item" && name == "tests")
        || std::iter::successors(node.prev_named_sibling(), |s| s.prev_named_sibling())
            .take(16)
            .take_while(|s| matches!(s.kind(), "attribute_item" | "line_comment"))
            .any(|s| {
                s.kind() == "attribute_item"
                    && s.utf8_text(source).is_ok_and(|t| {
                        t.contains("test") && !t.contains("not(test") && !t.contains("cfg_attr(")
                    })
            })
}

struct Walk<'a> {
    source: &'a [u8],
    items: Vec<Item>,
    partial: bool,
}

impl Walk<'_> {
    fn visit(
        &mut self,
        node: Node<'_>,
        owner: Option<&Arc<str>>,
        test: bool,
        call: Option<usize>,
        depth: usize,
    ) {
        if depth > 144 || self.items.len() >= 32_000 {
            self.partial = true;
            return;
        }
        let mut test = test;
        let mut owner = owner;
        let mut skip = None;
        let declared;
        if let Some((kind, id)) = declaration(node)
            && let Some(name) = self.name(id)
        {
            skip = Some(id.id());
            test |= test_decl(node, self.source, &name);
            self.items.push(Item {
                name: name.clone(),
                line: id.start_position().row + 1,
                end: node.end_position().row + 1,
                role: Role::Definition(kind),
                owner: owner.cloned(),
                test,
            });
            if kind == "function" {
                declared = name;
                owner = Some(&declared);
            }
        }
        if matches!(
            node.kind(),
            "identifier"
                | "field_identifier"
                | "property_identifier"
                | "type_identifier"
                | "shorthand_property_identifier"
                | "shorthand_field_identifier"
        ) && let Some(name) = self.name(node)
        {
            let line = node.start_position().row + 1;
            self.items.push(Item {
                name,
                line,
                end: line,
                test,
                owner: owner.cloned(),
                // Rust macro bodies (including assert! and assert_eq!) contain
                // token trees, not call_expression nodes. Treat an identifier
                // immediately followed by a parenthesized group as a candidate.
                role: if call == Some(node.id())
                    || (node.parent().is_some_and(|p| p.kind() == "token_tree")
                        && node.next_sibling().is_some_and(|n| {
                            n.kind() == "token_tree"
                                && self.source.get(n.start_byte()) == Some(&b'(')
                        }))
                {
                    Role::Call
                } else {
                    Role::Reference
                },
            });
            return;
        }
        let call = target(node).map(|id| id.id()).or(call);
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if Some(child.id()) != skip {
                self.visit(child, owner, test, call, depth + 1);
            }
        }
    }

    fn name(&self, node: Node<'_>) -> Option<Arc<str>> {
        let text = node.utf8_text(self.source).ok()?.trim_start_matches("r#");
        valid_name(text).then(|| text.into())
    }
}

pub(super) fn extract(path: &Path, source: &[u8]) -> Option<(Vec<Item>, bool)> {
    let mut parser = Parser::new();
    parser.set_language(&language(path)?).ok()?;
    let start = Instant::now();
    let mut timeout = |_: &tree_sitter::ParseState| start.elapsed() > Duration::from_secs(2);
    let tree = parser.parse_with_options(
        &mut |offset, _| source.get(offset..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut timeout)),
    )?;
    let root = tree.root_node();
    let mut walk = Walk {
        source,
        items: Vec::new(),
        partial: root.has_error(),
    };
    walk.visit(root, None, test_file(path), None, 0);
    Some((walk.items, walk.partial))
}
