use super::*;
use crate::tools::context::ExecCommandToolOutput;
use crate::tools::context::FunctionToolOutput;
use crate::tools::context::ToolOutput;
use crate::unified_exec::output::CapturedStream;
use codex_utils_absolute_path::test_support::PathExt;
use pretty_assertions::assert_eq;

#[test]
fn tool_memory_separates_adjacent_text_parts() {
    let first = "x".repeat(ARCHIVE_BYTES);
    let parts = [
        FunctionCallOutputContentItem::InputText {
            text: first.clone(),
        },
        FunctionCallOutputContentItem::InputText {
            text: "next".into(),
        },
    ];
    assert_eq!(large_content(&parts), Some(format!("{first}\nnext")));
}

#[tokio::test]
async fn tool_memory_keeps_call_identity_and_recovers_the_middle_before_truncation()
-> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let sqlite = SqliteConfig::new_for_testing(home.path().abs());
    let thread = ThreadId::new();
    let exec = ExecCommandToolOutput {
        event_call_id: "cmd".into(),
        chunk_id: "abc".into(),
        wall_time: Default::default(),
        raw_output: CapturedStream {
            text: format!(
                "{}\n中间错误 E_QUEUE_17\n{}",
                "ok\n".repeat(2000),
                "end\n".repeat(1500)
            ),
            omitted_bytes: 0,
        },
        truncation_policy: TruncationPolicy::Tokens(10_000),
        max_output_tokens: Some(512),
        process_id: Some(1234),
        exit_code: None,
        original_token_count: None,
        hook_command: None,
        tool_cwd: None,
    };
    let mut item: ResponseItem = exec
        .to_response_item(
            "call-1",
            &ToolPayload::Function {
                arguments: "{}".into(),
            },
        )
        .into();
    let ResponseItem::FunctionCallOutput { output, .. } = &item else {
        panic!()
    };
    assert!(!output.text_content().unwrap().contains("E_QUEUE_17"));
    archive(
        &sqlite,
        thread,
        &ToolName::plain("exec_command"),
        &mut item,
        exec.text_before_truncation(),
    )
    .await;
    let ResponseItem::FunctionCallOutput {
        call_id, output, ..
    } = item
    else {
        panic!()
    };
    assert_eq!(call_id.as_deref(), Some("call-1"));
    assert_eq!(output.success, Some(true));
    let preview = output.text_content().unwrap();
    assert!(preview.contains("session ID 1234"));
    assert!(!preview.contains("E_QUEUE_17"));
    let db = ToolArchive::open(&sqlite, thread).await?;
    let hits = db.search("中间错误").await?;
    assert_eq!(hits.len(), 1);
    assert!(preview.contains(&hits[0].id));
    assert!(
        db.read(&hits[0].id, hits[0].offset.try_into()?, 100)
            .await?
            .unwrap()
            .text
            .contains("E_QUEUE_17")
    );
    Ok(())
}

#[tokio::test]
async fn tool_memory_skips_small_and_mixed_results_and_fails_open() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let sqlite = SqliteConfig::new_for_testing(home.path().abs());
    let thread = ThreadId::new();
    let payload = ToolPayload::Function {
        arguments: "{}".into(),
    };
    let tool = ToolName::plain("test");
    for data in [
        FunctionToolOutput::from_text("x".repeat(ARCHIVE_BYTES), Some(true)),
        FunctionToolOutput::from_content(
            vec![
                FunctionCallOutputContentItem::InputText {
                    text: "x".repeat(ARCHIVE_BYTES + 1),
                },
                FunctionCallOutputContentItem::EncryptedContent {
                    encrypted_content: "private".into(),
                },
            ],
            Some(false),
        ),
    ] {
        let before: ResponseItem = data.to_response_item("call", &payload).into();
        let mut item = before.clone();
        archive(&sqlite, thread, &tool, &mut item, None).await;
        assert_eq!(item, before);
    }
    // A file in place of the archive directory forces a storage failure.
    std::fs::write(home.path().join("tool-archives"), [])?;
    let before: ResponseItem =
        FunctionToolOutput::from_text("x".repeat(ARCHIVE_BYTES + 1), Some(false))
            .to_response_item("call", &payload)
            .into();
    let mut item = before.clone();
    archive(&sqlite, thread, &tool, &mut item, None).await;
    assert_eq!(item, before);
    Ok(())
}
