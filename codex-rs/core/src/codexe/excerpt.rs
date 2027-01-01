//! Select literal excerpts from large archived text without changing the saved output.

use super::archive_id;
use super::is_instruction_turn_boundary;
use super::text_bytes;
use super::tool_memory;
use super::tool_result;
use codex_history::ResponseItemEnvelope;
use codex_protocol::models::ContentItem;
use codex_protocol::models::FunctionCallOutputBody;
use codex_protocol::models::ResponseItem;

/// Bind each result to the preceding user request. A later steer must not rewrite a cached excerpt.
pub(super) fn select(items: &mut [ResponseItemEnvelope]) {
    let mut query = String::new();
    for entry in items {
        if is_instruction_turn_boundary(entry)
            && let ResponseItem::Message { role, content, .. } = &entry.item
            && role == "user"
        {
            query = content
                .iter()
                .rev()
                .find_map(|item| match item {
                    ContentItem::InputText { text } => Some(focus(text)),
                    _ => None,
                })
                .unwrap_or_default();
        }
        if let Some(id) = archive_id(entry)
            && let Some((_, output)) = tool_result(&entry.item)
            && output.success != Some(false)
            && text_bytes(output) > THRESHOLD
            && let Some(original) = tool_memory::plain_text(&output.body)
            && let Some(short) = excerpt(&original, &query, id)
            && let (ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. }) = &mut entry.item
        {
            output.body = FunctionCallOutputBody::Text(short);
        }
    }
}

const EDGE: usize = 384;
const WINDOW: usize = 5 * 1024;
const THRESHOLD: usize = 8 * 1024;

fn focus(text: &str) -> String {
    text.chars()
        .take(4096)
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn score(line: &str, query: &str) -> usize {
    let mut declaration = false;
    let mut best = 0;
    let line = &line[..line.floor_char_boundary(384)];
    for word in line
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
    {
        if matches!(
            word,
            "class"
                | "def"
                | "fn"
                | "func"
                | "function"
                | "struct"
                | "enum"
                | "trait"
                | "impl"
                | "interface"
        ) {
            declaration = true;
            continue;
        }
        if (4..=80).contains(&word.len()) {
            let key = focus(word);
            if key.len() >= 4 && query.contains(&key) {
                best = best.max(key.len().min(24) + if declaration { 16 } else { 0 });
            }
        }
        declaration = false;
    }
    best
}

fn after_line(text: &str, position: usize) -> usize {
    let i = text.floor_char_boundary(position.min(text.len()));
    text.as_bytes()[i..]
        .iter()
        .take(160)
        .position(|b| *b == b'\n')
        .map_or(i, |n| i + n + 1)
}

fn excerpt(text: &str, query: &str, id: &str) -> Option<String> {
    if text.len() <= THRESHOLD {
        return None;
    }
    let mut best = 0;
    let mut anchor = 0;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let rank = score(line, query);
        if rank > best {
            best = rank;
            anchor = pos;
        }
        pos += line.len();
    }
    let mut result = format!(
        "[Excerpt; full output archived. memory_read id={id}, or memory_search for a literal match.]\n"
    );
    if best < 6 {
        let side = WINDOW / 2 + EDGE;
        result.push_str(&text[..after_line(text, side)]);
        result.push_str("\n[... omitted ...]\n");
        result.push_str(&text[after_line(text, text.len() - side)..]);
        return Some(result);
    }
    let start = anchor.saturating_sub(WINDOW / 5).min(text.len() - WINDOW);
    let end = after_line(text, start + WINDOW);
    if start > EDGE + 256 {
        result.push_str(&text[..after_line(text, EDGE)]);
        result.push_str("\n[... omitted ...]\n");
        result.push_str(&text[after_line(text, start)..end]);
    } else {
        result.push_str(&text[..end]);
    }
    if text.len() - end > EDGE + 256 {
        result.push_str("\n[... omitted ...]\n");
        result.push_str(&text[after_line(text, text.len() - EDGE)..]);
    } else {
        result.push_str(&text[end..]);
    }
    Some(result)
}
#[cfg(test)]
mod tests {
    use super::THRESHOLD;
    use super::excerpt;
    use super::focus;

    #[test]
    fn tool_memory_excerpt_prefers_named_code_and_is_safe_on_unicode() {
        let before = "甲丙尾词🙂\n".repeat(800);
        let after = "embedded text\n".repeat(900);
        let source = format!(
            "status 0\n{before}\npub fn update_window(input: &str) {{\n    refresh(input);\n}}\n{after}tail"
        );
        let preview = excerpt(
            &source,
            &focus("Fix updateWindow to keep the last record"),
            "abc",
        )
        .unwrap();
        assert!(preview.contains("id=abc"));
        assert!(preview.contains("status 0"));
        assert!(preview.contains("pub fn update_window(input: &str)"));
        assert!(preview.contains("refresh(input)"));
        assert!(preview.ends_with("tail"));
        assert!(preview.len() < THRESHOLD);
        assert!(excerpt(&"a".repeat(THRESHOLD), "q", "abc").is_none());
    }

    #[test]
    fn tool_memory_excerpt_no_match_keeps_both_ends_of_a_long_line() {
        let source = format!("top-{}-end", "⚙️🙂".repeat(2048));
        let preview = excerpt(&source, "none", "d").unwrap();
        assert!(preview.contains("top-") && preview.ends_with("-end"));
        assert!(preview.len() < THRESHOLD);
    }

    #[test]
    fn tool_memory_excerpt_boundaries_are_ordered_for_every_anchor() {
        for i in (0..10_000).step_by(53) {
            let source = format!(
                "{}\nclass UserRegistry:\n    pass\n{}",
                "文".repeat(i / 3),
                "🙂".repeat((10_000 - i) / 4)
            );
            let preview = excerpt(
                &source,
                &focus("UserRegistry"),
                "0123456789abcdef0123456789abcdef",
            )
            .unwrap();
            assert!(preview.contains("class UserRegistry:"));
            assert!(preview.len() < THRESHOLD);
        }
    }
}
