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
    project(&mut wire, Mode::Strict);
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
    project(&mut history, Mode::Strict);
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
    project(&mut history, Mode::Strict);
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

fn cache_call(step: u64, len: usize) -> [ResponseItemEnvelope; 2] {
    let id = format!("call-{step}");
    let call = entry(
        step,
        json!({"type":"custom_tool_call", "call_id":id, "name":"exec",
        "input":format!("text({step})\n// codexe: finding-{step}.")}),
    );
    let mut result = entry(
        step,
        json!({"type":"custom_tool_call_output","call_id":id,
        "output":[{"type":"input_text","text":"x".repeat(len)}]}),
    );
    result
        .metadata
        .as_mut()
        .unwrap()
        .codexe
        .get_or_insert_default()
        .archive_id = Some(format!("saved-{step}"));
    [call, result]
}

#[test]
fn tool_memory_repeated_commentary_and_exec_note_appears_only_once() {
    let mut wire = vec![entry(
        1,
        json!({"type":"message","role":"assistant","content":[
            {"type":"output_text","text":"Reading file.\n<codexe_note>finding-1.</codexe_note>"}
        ]}),
    )];
    wire.extend(cache_call(1, 1024));
    project(&mut wire, Mode::CacheFirst);
    let text =
        serde_json::to_string(&wire.iter().map(|item| &item.item).collect::<Vec<_>>()).unwrap();
    assert_eq!(text.matches("finding-1.").count(), 1);
    assert!(text.contains("// codexe: finding-1."));
    assert!(text.contains("Reading file."));
}

#[test]
fn tool_memory_extra_declarations_keep_the_shared_prefix_and_other_namespaces() {
    let declaration = |name: &str| json!({"type":"function","name":name,"description":format!("Use {name}"),"parameters":{"type":"object"}});
    let ns = |name: &str, tools: Vec<serde_json::Value>| json!({"type":"namespace","name":name,"description":"shared","tools":tools});
    let make = |tools: Vec<serde_json::Value>| -> ResponseItem {
        serde_json::from_value(json!({"type":"additional_tools","role":"developer","tools":tools}))
            .unwrap()
    };
    let exec = declaration("exec");
    let search = declaration("memory_search");
    let read = declaration("memory_read");
    let wait = declaration("wait");
    let other = ns("remote", vec![exec.clone(), search.clone(), read.clone()]);
    let first = make(vec![
        ns(
            "functions",
            vec![exec.clone(), search.clone(), read.clone(), wait.clone()],
        ),
        other.clone(),
    ]);
    let saved = first.clone();
    let base=entry(0,json!({"type":"message","role":"developer","content":[{"type":"input_text","text":"common instructions"}]})).item;
    let mut prefix = vec![first, base.clone()];
    let additions = tool_memory::split_declarations(&mut prefix).unwrap();
    assert_eq!(
        prefix,
        vec![
            make(vec![
                ns("functions", vec![exec.clone(), wait]),
                other.clone()
            ]),
            base
        ]
    );
    assert_eq!(
        additions,
        make(vec![ns("functions", vec![search.clone(), read.clone()])])
    );
    assert_ne!(prefix[0], saved);
    assert!(tool_memory::split_declarations(&mut prefix).is_none());
    for unsupported in [
        make(vec![other]),
        make(vec![ns("functions", vec![exec, search.clone()])]),
        make(vec![ns("functions", vec![read, search])]),
    ] {
        let mut window = vec![unsupported.clone()];
        assert!(tool_memory::split_declarations(&mut window).is_none());
        assert_eq!(window, vec![unsupported]);
    }
}

#[test]
fn tool_memory_lean_shows_only_archived_text_and_keeps_originals_in_history() {
    let user = |step, text| {
        entry(
            step,
            json!({"type":"message","role":"user","content":[
        {"type":"input_text","text":text}]}),
        )
    };
    let data = format!(
        "start\n{}\nfn update_window() {{}}\n{}\ntail",
        "left\n".repeat(1400),
        "right\n".repeat(1300)
    );
    let [call, mut result] = cache_call(1, 0);
    let ResponseItem::CustomToolCallOutput { output, .. } = &mut result.item else {
        unreachable!()
    };
    output.body = FunctionCallOutputBody::Text(data.clone());
    let mut history = vec![user(0, "Fix updateWindow"), call, result.clone()];
    let mut projected = history.clone();
    project(&mut projected, Mode::Lean);
    let text = |entry: &ResponseItemEnvelope| {
        tool_memory::plain_text(&tool_result(&entry.item).unwrap().1.body).unwrap()
    };
    let view = text(projected.last().unwrap());
    assert!(view.contains("id=saved-1"));
    assert!(view.contains("fn update_window"));
    assert!(view.len() < data.len());
    history.push(user(2, "Now check another function"));
    let mut next = history.clone();
    project(&mut next, Mode::Lean);
    assert!(next.starts_with(&projected));
    project(&mut history, Mode::CacheFirst);
    assert_eq!(text(&history[history.len() - 2]), data);

    let mut unarchived = result.clone();
    unarchived.metadata = None;
    let mut failed = result.clone();
    let ResponseItem::CustomToolCallOutput { output, .. } = &mut failed.item else {
        unreachable!()
    };
    output.success = Some(false);
    let mut mixed = result;
    let ResponseItem::CustomToolCallOutput { output, .. } = &mut mixed.item else {
        unreachable!()
    };
    output.body=serde_json::from_value(json!([
        {"type":"input_text","text":data},{"type":"input_image","image_url":"data:image/png;base64,AA=="}
    ])).unwrap();
    let protected = [unarchived, failed, mixed];
    let mut copy = protected.clone();
    excerpt::select(&mut copy);
    assert_eq!(protected, copy);
}

#[test]
fn tool_memory_cache_first_preserves_previous_requests_and_server_outputs() {
    let mut history = vec![entry(
        0,
        json!({"type":"message","role":"user",
        "content":[{"type":"input_text","text":"original request"}]}),
    )];
    let mut previous = history.clone();
    project(&mut previous, Mode::CacheFirst);
    for step in 1..=8 {
        let pair = cache_call(step, 4_096);
        previous.push(pair[0].clone());
        history.extend(pair);
        let mut wire = history.clone();
        project(&mut wire, Mode::CacheFirst);
        assert!(wire.starts_with(&previous));
        assert_eq!(wire.len(), previous.len() + 1);
        previous = wire;
    }
    let reply = reply(9);
    history.push(reply);
    let mut wire = history.clone();
    project(&mut wire, Mode::CacheFirst);
    assert!(wire.starts_with(&previous));
    let last = last_assistant_message_from_item(&wire.last().unwrap().item, false).unwrap();
    assert_eq!(last, "answer-9\n<codexe_note>步骤 9</codexe_note>");
    assert_eq!(
        last_assistant_message_from_item(&history.last().unwrap().item, false).unwrap(),
        "answer-9"
    );
}

#[test]
fn tool_memory_batches_only_recoverable_large_outputs_and_protects_a_large_tail() {
    let mut history = Vec::new();
    for (i, size) in [BATCH_BYTES, 100, BATCH_BYTES, 4_096]
        .into_iter()
        .enumerate()
    {
        history.extend(cache_call(i as u64 + 1, size));
    }
    let mut failed = cache_call(5, BATCH_BYTES);
    failed[1].metadata.as_mut().unwrap().codexe = None;
    history.extend(failed);
    assert_eq!(batch_end(&history, &HashSet::new()), 0);
    history.extend(cache_call(6, 3000));
    history.extend(cache_call(7, 3000));
    let mut wire = history.clone();
    project(&mut wire, Mode::CacheFirst);
    let lengths = wire
        .iter()
        .filter_map(|e| tool_result(&e.item).map(|(_, o)| text_bytes(o)))
        .collect::<Vec<_>>();
    assert!(lengths[0] < 100 && lengths[2] < 100 && lengths[3] < 100);
    assert_eq!(lengths[1], 100);
    assert_eq!(lengths[4..], [BATCH_BYTES, 3000, 3000]);
    history.extend(cache_call(8, 3000));
    project(&mut history, Mode::CacheFirst);
    assert!(history.starts_with(&wire));
}

#[test]
fn tool_memory_cache_first_keeps_checkpoint_fallbacks_and_new_notes_once() {
    let prior = (1..=5).map(reply).collect::<Vec<_>>();
    let mut history = vec![
        entry(
            0,
            json!({"type":"message","role":"user","content":[{"type":"input_text","text":"task"}]}),
        ),
        reply(4),
        reply(5),
    ];
    checkpoint(&prior, &mut history);
    history.push(entry(
        6,
        json!({"type":"function_call","call_id":"xyz","name":"lookup","arguments":"{}"}),
    ));
    let mut first = history.clone();
    project(&mut first, Mode::CacheFirst);
    history.extend(cache_call(7, 10));
    project(&mut history, Mode::CacheFirst);
    assert!(history.starts_with(&first));
    let text = history
        .iter()
        .filter_map(|e| last_assistant_message_from_item(&e.item, false))
        .collect::<Vec<_>>()
        .join("\n");
    for n in 1..=5 {
        assert_eq!(text.matches(&format!("步骤 {n}")).count(), 1);
    }
    assert_eq!(text.matches("Called lookup").count(), 1);
}
