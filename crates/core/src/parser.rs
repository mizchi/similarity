use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use oxc_ast::AstKind;
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use std::rc::Rc;

use crate::tree::TreeNode;

/// Parse TypeScript code and convert to `TreeNode` structure
///
/// # Errors
///
/// Returns an error if parsing fails due to syntax errors
pub fn parse_and_convert_to_tree(
    filename: &str,
    source_text: &str,
) -> Result<Rc<TreeNode>, String> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(filename).unwrap_or(SourceType::tsx());
    let ret = Parser::new(&allocator, source_text, source_type).parse();

    if !ret.errors.is_empty() {
        // Create a more readable error message
        let error_messages: Vec<String> =
            ret.errors.iter().map(|e| e.message.to_string()).collect();
        return Err(format!("Parse errors: {}", error_messages.join(", ")));
    }

    let mut id_counter = 0;
    Ok(ast_to_tree_node(&ret.program, &mut id_counter))
}

/// Builds a `TreeNode` for every AST node by walking the whole tree with oxc's visitor.
/// Labels are node types, with the name for identifiers and the operator or value where it changes meaning.
/// A function declaration and an arrow function get the same shape: both are labelled `Function`, the
/// declaration's own name is left out, and `ExpressionStatement` wrappers are skipped.
struct TreeBuilder {
    /// Open nodes; `None` marks a skipped node whose children go to the nearest open parent.
    stack: Vec<Option<TreeNode>>,
    root: Option<TreeNode>,
    id_counter: usize,
    /// Span of the name of the function being entered, which is left out of the tree.
    skip_name: Option<Span>,
    /// Spans of the statements that hold an arrow's expression body (`() => g()`).
    /// They become `ReturnStatement`, so `() => g()` differs from `() => { g(); }`.
    implicit_returns: Vec<Span>,
    /// Byte offset where each source line starts, to turn spans into line numbers.
    line_starts: Vec<u32>,
}

impl TreeBuilder {
    /// 1-based line that holds byte `offset`.
    fn line_of(&self, offset: u32) -> u32 {
        self.line_starts.partition_point(|&start| start <= offset) as u32
    }

    fn add_to_parent(&mut self, node: TreeNode) {
        match self.stack.iter_mut().rev().find_map(Option::as_mut) {
            Some(parent) => parent.add_child(Rc::new(node)),
            None => self.root = Some(node),
        }
    }
}

impl<'a> Visit<'a> for TreeBuilder {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        if let AstKind::BindingIdentifier(ident) = kind {
            if self.skip_name == Some(ident.span) {
                self.stack.push(None);
                return;
            }
        }
        let ty = format!("{:?}", kind.ty());
        let (label, value) = match kind {
            AstKind::ExpressionStatement(stmt) => {
                if !self.implicit_returns.contains(&stmt.span) {
                    self.stack.push(None);
                    return;
                }
                ("ReturnStatement".to_string(), "ReturnStatement".to_string())
            }
            AstKind::Function(func) => {
                self.skip_name = func.id.as_ref().map(|id| id.span);
                ("Function".to_string(), ty)
            }
            AstKind::ArrowFunctionExpression(arrow) => {
                if arrow.expression {
                    self.implicit_returns.extend(arrow.body.statements.first().map(GetSpan::span));
                }
                ("Function".to_string(), ty)
            }
            // Identifiers are labelled by their name, so a rename costs `rename_cost`.
            AstKind::IdentifierReference(ident) => (ident.name.to_string(), ident.name.to_string()),
            AstKind::BindingIdentifier(ident) => (ident.name.to_string(), ident.name.to_string()),
            AstKind::IdentifierName(ident) => (ident.name.to_string(), ident.name.to_string()),
            AstKind::PrivateIdentifier(ident) => {
                (format!("#{}", ident.name), format!("#{}", ident.name))
            }
            // Operators and literals are part of what code does: `a + b` is not `a - b`.
            AstKind::BinaryExpression(expr) => (format!("{ty}:{}", expr.operator.as_str()), ty),
            AstKind::LogicalExpression(expr) => (format!("{ty}:{}", expr.operator.as_str()), ty),
            AstKind::AssignmentExpression(expr) => (format!("{ty}:{}", expr.operator.as_str()), ty),
            AstKind::UnaryExpression(expr) => (format!("{ty}:{}", expr.operator.as_str()), ty),
            AstKind::UpdateExpression(expr) => {
                let fix = if expr.prefix { "prefix" } else { "postfix" };
                (format!("{ty}:{}:{fix}", expr.operator.as_str()), ty)
            }
            AstKind::StringLiteral(lit) => (format!("{ty}:{}", lit.value), ty),
            AstKind::NumericLiteral(lit) => (format!("{ty}:{}", lit.value), ty),
            AstKind::BooleanLiteral(lit) => (format!("{ty}:{}", lit.value), ty),
            _ => (ty.clone(), ty),
        };
        let span = kind.span();
        let mut node = TreeNode::new(label, value, self.id_counter);
        node.lines =
            Some((self.line_of(span.start), self.line_of(span.end.max(span.start + 1) - 1)));
        self.stack.push(Some(node));
        self.id_counter += 1;
    }

    fn leave_node(&mut self, _kind: AstKind<'a>) {
        if let Some(Some(node)) = self.stack.pop() {
            self.add_to_parent(node);
        }
    }
}

pub fn ast_to_tree_node(program: &Program, id_counter: &mut usize) -> Rc<TreeNode> {
    let line_starts = std::iter::once(0)
        .chain(program.source_text.match_indices('\n').map(|(i, _)| i as u32 + 1))
        .collect();
    let mut builder = TreeBuilder {
        stack: Vec::new(),
        root: None,
        id_counter: *id_counter,
        skip_name: None,
        implicit_returns: Vec::new(),
        line_starts,
    };
    builder.visit_program(program);
    *id_counter = builder.id_counter;
    Rc::new(
        builder
            .root
            .unwrap_or_else(|| TreeNode::new("Program".to_string(), "Program".to_string(), 0)),
    )
}
