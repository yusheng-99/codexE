use super::*;
use codex_utils_absolute_path::test_support::PathExt;
use pretty_assertions::assert_eq;

#[tokio::test]
async fn tool_archive_round_trips_unicode_after_reopen_and_isolates_threads() -> anyhow::Result<()>
{
    let home = tempfile::tempdir()?;
    let sqlite = SqliteConfig::new_for_testing(home.path().abs());
    let thread = ThreadId::new();
    let text = format!(
        "{}\n队列异常 🦀 E_QUEUE_17 100%\r\n{}",
        "开始".repeat(500),
        "✓".repeat(80)
    );
    let archive = ToolArchive::open(&sqlite, thread).await?;
    let id = archive.save("exec_command", &text).await?;
    archive.0.close().await;

    let reopened = ToolArchive::open(&sqlite, thread).await?;
    for query in ["队列异常", "异常", "🦀", "e_queue_17", "100%", "%", "_"] {
        let hits = reopened.search(query).await?;
        assert_eq!(hits.len(), 1, "{query}");
        assert_eq!(hits[0].id, id);
        assert!(hits[0].snippet.contains("队列异常"));
        let page = reopened
            .read(&id, hits[0].offset.try_into()?, 240)
            .await?
            .unwrap();
        assert_eq!(hits[0].snippet, page.text);
    }
    for literal in ["%队列%", "E_Q_EUE", "\" OR 1=1 --", "NOT *"] {
        assert!(reopened.search(literal).await?.is_empty());
    }
    let mut restored = String::new();
    let mut offset = 0;
    loop {
        let page = reopened.read(&id, offset, 127).await?.unwrap();
        restored.push_str(&page.text);
        let Some(next) = page.next_offset else { break };
        offset = next.try_into()?;
    }
    assert_eq!(restored, text);
    let other = ToolArchive::open(&sqlite, ThreadId::new()).await?;
    assert!(other.search("队列").await?.is_empty());
    assert!(other.read(&id, 0, 80).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn tool_archive_parallel_calls_share_the_same_new_thread() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let sqlite = SqliteConfig::new_for_testing(home.path().abs());
    let thread = ThreadId::new();
    let config = &sqlite;
    let write = |text: &'static str| async move {
        ToolArchive::open(config, thread)
            .await?
            .save("exec", text)
            .await
    };
    let (a, b, c) = tokio::try_join!(write("first"), write("second"), write("third"))?;
    let archive = ToolArchive::open(&sqlite, thread).await?;
    for (id, text) in [(a, "first"), (b, "second"), (c, "third")] {
        assert_eq!(archive.read(&id, 0, 10).await?.unwrap().text, text);
    }
    Ok(())
}

#[tokio::test]
async fn tool_archive_bounds_results_and_rejects_invalid_ranges() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let sqlite = SqliteConfig::new_for_testing(home.path().abs());
    let archive = ToolArchive::open(&sqlite, ThreadId::new()).await?;
    for n in 0..7 {
        archive.save("exec_command", &format!("output {n}")).await?;
    }
    let recent = archive.search("").await?;
    assert_eq!(recent.len(), 5);
    assert_eq!(recent[0].snippet, "output 6");
    let id = &recent[0].id;
    assert!(archive.read(id, 0, 0).await.is_err());
    assert!(archive.read(id, 0, 4097).await.is_err());
    assert!(archive.read(id, u32::MAX, 1).await?.is_none());
    assert!(archive.read("' OR 1=1 --", 0, 32).await?.is_none());
    assert!(archive.search(&"字".repeat(129)).await.is_err());
    assert!(archive.save("exec_command", "binary\0data").await.is_err());
    Ok(())
}
