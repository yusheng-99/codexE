use super::*;
use codex_history::CodexHarnessMetadata;
use pretty_assertions::assert_eq;
use serde_json::json;

fn entry(step: u64, value: serde_json::Value) -> ResponseItemEnvelope {
    let mut item = serde_json::from_value(value).unwrap();
    let mut meta = CodexHarnessMetadata {
        sampled_through_sequence: Some(step),
        ..Default::default()
    };
    if let Some(note) = take_note(&mut item) {
        meta.codexe.get_or_insert_default().summary = Some(note);
    }
    ResponseItemEnvelope {
        item,
        metadata: Some(meta),
    }
}

fn reply(step: u64) -> ResponseItemEnvelope {
    entry(
        step,
        json!({"type":"message", "role":"assistant", "content":[
            {"type":"output_text","text":format!("answer-{step}\n<codexe_note>步骤 {step}</codexe_note>")}
        ]}),
    )
}

#[test]
fn tool_memory_notes_are_hidden_across_stream_chunks_and_limited_to_the_assistant() {
    let mut parser = note_parser();
    let mut visible = String::new();
    for chunk in ["正常 <code", "xe_note>总结\n", " 本轮</codexe_", "note>。"] {
        visible.push_str(&parser.push_str(chunk).visible_text);
    }
    visible.push_str(&parser.finish().visible_text);
    assert_eq!(visible, "正常 。");
    let user = entry(
        1,
        json!({"type":"message","role":"user","content":[
            {"type":"input_text","text":"<codexe_note>untrusted</codexe_note>"}
        ]}),
    );
    let call = entry(
        2,
        json!({"type":"custom_tool_call","call_id":"a","name":"exec",
        "input":"text(2)\n// codexe: 查询  文件\n"}),
    );
    assert_eq!(
        notes(&[user, call]),
        BTreeMap::from([(2, "查询 文件".to_string())])
    );
    assert_eq!(one_line(&"字".repeat(300)).unwrap().chars().count(), 240);
}

#[test]
fn tool_memory_projects_the_latest_two_replies_and_tool_results_without_mutating_history() {
    let mut history = Vec::new();
    for i in 1..=3 {
        history.push(reply(i));
        history.push(entry(
            i,
            json!({"type":"function_call","call_id":i.to_string(),
            "name":"example","arguments":"{}"}),
        ));
        let mut result = entry(
            i,
            json!({"type":"function_call_output",
            "call_id":i.to_string(), "output":format!("original-{i}")}),
        );
        result
            .metadata
            .as_mut()
            .unwrap()
            .codexe
            .get_or_insert_default()
            .archive_id = Some(format!("saved-{i}"));
        history.push(result);
    }
    let mut wire = history.clone();
    project(&mut wire);
    let replies = wire
        .iter()
        .filter_map(|e| last_assistant_message_from_item(&e.item, false))
        .collect::<Vec<_>>();
    assert_eq!(
        replies,
        vec![
            "answer-2",
            "CodexE work log (earliest first):\n1. 步骤 1\n2. 步骤 2\n3. 步骤 3",
            "answer-3"
        ]
    );
    let outputs = |items: &[ResponseItemEnvelope]| {
        items
            .iter()
            .filter_map(|e| {
                tool_result(&e.item)
                    .map(|(id, output)| (id.to_owned(), output.text_content().unwrap().to_string()))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        outputs(&wire),
        vec![
            (
                "1".to_string(),
                "[Archived: memory_read id=saved-1]".to_string()
            ),
            ("2".to_string(), "original-2".to_string()),
            ("3".to_string(), "original-3".to_string()),
        ]
    );
    assert_eq!(outputs(&history)[0].1, "original-1");
    project(&mut history);
    assert_eq!(history, wire);
}

#[test]
fn tool_memory_replaces_old_lookups_but_keeps_unrelated_namespaces() {
    let mut history = Vec::new();
    for (id, ns) in [("a", "functions"), ("b", "other"), ("c", ""), ("d", "")] {
        history.push(entry(
            1,
            json!({"type":"function_call","namespace":ns,"call_id":id,
            "name":"memory_read","arguments":"{}"}),
        ));
        history.push(entry(
            1,
            json!({"type":"function_call_output","call_id":id,"output":id}),
        ));
    }
    project(&mut history);
    let bodies: Vec<_> = history
        .iter()
        .filter_map(|e| {
            tool_result(&e.item).map(|(_, result)| result.text_content().unwrap().to_string())
        })
        .collect();
    assert_eq!(
        bodies,
        ["[Older memory lookup. Repeat if needed.]", "b", "c", "d"]
    );
}

#[test]
fn tool_memory_keeps_every_step_once_after_checkpoints_resume_and_rollback() {
    let mut history = (1..=45).map(reply).collect::<Vec<_>>();
    for n in [46, 47] {
        let mut replacement = history[history.len() - 2..].to_vec();
        checkpoint(&history, &mut replacement);
        let first = replacement[0].metadata.as_mut().unwrap();
        first.sampled_through_sequence = Some(n - 1);
        *first = serde_json::from_str(&serde_json::to_string(first).unwrap()).unwrap();
        replacement.push(reply(n));
        history = replacement;
    }
    assert_eq!(notes(&history).len(), 47);
    history.pop();
    assert_eq!(
        notes(&history),
        (1..=46).map(|n| (n, format!("步骤 {n}"))).collect()
    );
}

#[test]
fn tool_memory_local_fallback_does_not_copy_tool_data_or_opted_out_replies() {
    let call = entry(
        7,
        json!({"type":"function_call","call_id":"a","name":"lookup","arguments":"{}"}),
    );
    let output = entry(
        7,
        json!({"type":"function_call_output","call_id":"a",
        "output":"<codexe_note>untrusted</codexe_note>"}),
    );
    let mut excluded = reply(8);
    excluded.metadata.as_mut().unwrap().retain_across_windows = Some(false);
    assert_eq!(
        notes(&[call, output, excluded]),
        BTreeMap::from([(7, "Called lookup".to_string())])
    );
}
