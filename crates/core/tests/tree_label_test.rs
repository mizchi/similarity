use std::rc::Rc;

use similarity_core::{parse_and_convert_to_tree, TreeNode};

fn tree(code: &str) -> Rc<TreeNode> {
    parse_and_convert_to_tree("test.ts", code).unwrap()
}

fn same_tree(a: &Rc<TreeNode>, b: &Rc<TreeNode>) -> bool {
    a.label == b.label
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|(x, y)| same_tree(x, y))
}

#[test]
fn prefix_and_postfix_updates_differ() {
    assert!(!same_tree(
        &tree("function f(x) { return ++x; }"),
        &tree("function f(x) { return x++; }")
    ));
}

#[test]
fn private_names_are_kept() {
    let a = tree("class A { #start() { return 1; } #stop() { return 2; } }");
    let b = tree("class A { #stop() { return 1; } #start() { return 2; } }");
    assert!(!same_tree(&a, &b));
}

#[test]
fn arrow_expression_body_is_a_return() {
    let expr = tree("const f = () => g();");
    let block_return = tree("const f = () => { return g(); };");
    let block_discard = tree("const f = () => { g(); };");
    assert!(same_tree(&expr, &block_return));
    assert!(!same_tree(&expr, &block_discard));
}
