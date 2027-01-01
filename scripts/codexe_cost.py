"""按 GPT-6.3 Astra 标准文本单价复算本地报告或单个 Codex 会话，价格核对日期为 2027-01-01。"""
import json
import sys
from decimal import Decimal as D
from pathlib import Path

SOURCE = "https://developers.openai.com/api/docs/models/gpt-6.3-astra"
CACHING = "https://developers.openai.com/api/docs/guides/prompt-caching"
SHORT = (D(8), D(".40"), D(10), D(20), D(40))
LONG = (D(16), D(".80"), D(20), D(40), D(60))
KEYS = ("ordinary_input", "cached_input", "write_30m", "write_12h", "output")
LABELS = ("普通输入", "缓存命中", "30 分钟写入", "12 小时写入", "输出含推理", "合计")


def cost(row):
    inp, cached, out = (row[k] for k in ("input_tokens", "cached_input_tokens", "output_tokens"))
    writes = row.get("cache_write_input_tokens", 0)
    detail = row.get("cache_write_tokens_details") or {}
    w30, w12 = detail.get("ttl_30m_tokens", 0), detail.get("ttl_12h_tokens", 0)
    if w30 + w12 != writes:
        raise ValueError("缓存写入记录没有区分 30 分钟和 12 小时，单一估算值不可靠。")
    quantities = (inp - cached - writes, cached, w30, w12, out)
    if not all(type(n) is int and n >= 0 for n in quantities):
        raise ValueError("输入、缓存或输出计数不一致。")
    rates = SHORT if inp <= 272000 else LONG
    fees = {k: D(n) * rate / 1000000 for k, n, rate in zip(KEYS, quantities, rates)}
    fees["total"] = sum(fees.values())
    return fees


def price_run(run):
    if run["recorded_models"] != ["gpt-6.3-astra"] or not run["request_usage"]:
        raise ValueError("仅支持全部用量记录均为 gpt-6.3-astra 的会话。")
    totals = {k: D(0) for k in (*KEYS, "total")}
    for usage in run["request_usage"]:
        fee = cost(usage)
        for key in totals:
            totals[key] += fee[key]
    return totals


def read_runs(path):
    if path.suffix.lower() != ".jsonl":
        doc = json.loads(path.read_text(encoding="utf-8-sig"))
        return doc.get("runs", [doc])
    records, seen, models = [], set(), set()
    with path.open(encoding="utf-8-sig") as f:
        for line in f:
            if not line.strip():
                continue
            event = json.loads(line)
            if event.get("type") != "token_usage_record":
                continue
            item = event["payload"]
            key = item.get("response_id")
            if key and key in seen:
                continue
            seen.add(key)
            models.add(item.get("model"))
            records.append(item["usage"])
    return [dict(arm="本地会话", recorded_models=list(models), request_usage=records)]


if __name__ == "__main__":
    assert cost({"input_tokens": 272000, "cached_input_tokens": 0, "output_tokens": 0})["total"] == D("2.176")
    assert cost({"input_tokens": 272001, "cached_input_tokens": 0, "output_tokens": 0})["total"] == D("4.352016")
    assert cost({"input_tokens": 100, "cached_input_tokens": 30, "cache_write_input_tokens": 20,
                 "cache_write_tokens_details": {"ttl_30m_tokens": 15, "ttl_12h_tokens": 5},
                 "output_tokens": 5, "reasoning_output_tokens": 3})["total"] == D("0.000862")
    if len(sys.argv) != 2:
        sys.exit("用法  python scripts/codexe_cost.py <会话.jsonl 或实验报告.json>")
    path = Path(sys.argv[1])
    try:
        for run in read_runs(path):
            fees = price_run(run)
            print(f"{run['arm']} 共 {len(run['request_usage'])} 次请求，按 API 标准文本单价估算")
            print("，".join(f"{label} \u0024{fees[key]:.7f}" for label, key in zip(LABELS, fees)))
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as e:
        sys.exit(f"无法计算。{e}")
