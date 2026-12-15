use branchlearn::core::{
    matcher::{match_quote, MatchCandidate},
    models::{BlockKind, QuoteInput, QuoteMatch},
};

fn locate(text: &str, answers: &[&str]) -> QuoteMatch {
    let candidates: Vec<_> = answers
        .iter()
        .rev()
        .enumerate()
        .map(|(i, answer)| MatchCandidate {
            node_id: (answers.len() - i).to_string(),
            answer: answer.to_string(),
        })
        .collect();
    match_quote(
        &QuoteInput {
            text: text.into(),
            ..Default::default()
        },
        &candidates,
        0.68,
    )
}

#[test]
fn composition_and_juxtaposition_have_distinct_sources() {
    let product = r"$$U(g)U(h) = c(g,h)\,U(gh).$$";
    let composition = r"$$U(g) \circ U(h) = c(g, h)\, U(gh),$$";
    for (text, answers) in [
        ("U(g)U(h)=c(g,h)U(gh)", [product, composition]),
        ("U(g)∘U(h)=c(g,h)U(gh)", [composition, product]),
    ] {
        let found = locate(text, &answers);
        assert_eq!(found.source_node_id.as_deref(), Some("1"));
        assert_eq!(found.block_kind, Some(BlockKind::DisplayMath));
    }
}

#[test]
fn rendered_scripts_across_blocks_anchor_at_end_of_definition() {
    let definition = r"#### 归一化余链
取 $f \in C^1_{\mathrm{norm}}(H, A)$，考虑映射 $\delta : C^1_{\mathrm{norm}}(H, A) \to \operatorname{Map}(H \times H, A)$。
$$(\delta f)(x, y) := f(x)\,f(y)\,f(xy)^{-1}.$$
这里 $A$ 为**交换群**。

---";
    let quote = "归一化余链
取 f∈Cnorm1(H,A)，考虑映射 δ:Cnorm1(H,A)→Map(H×H,A)。

(δf)(x,y):=f(x)f(y)f(xy)−1.

这里 A 为交换群。";
    let found = locate(quote, &[definition, r"$$Z(A) = A.$$"]);
    assert_eq!(found.source_node_id.as_deref(), Some("1"));
    assert_eq!(found.block_index, Some(3));
    assert_eq!(found.confidence, 0.94);
}

#[test]
fn repeated_definition_prefers_latest_for_both_script_orders() {
    let formula = r"$C^1_{\mathrm{norm}}(H, A) := \{ f : H \to A \mid f(e) = 1 \}$";
    for quote in ["Cnorm1(H,A):={f:H→A∣f(e)=", "C1norm(H,A)"] {
        let found = locate(quote, &[formula, formula]);
        assert_eq!(found.source_node_id.as_deref(), Some("2"));
        assert_eq!(found.confidence, 0.94);
    }
}
