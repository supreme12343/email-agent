# 11-email-agent

Inbox triage agent in std-only Rust. **Honest scope:** no mailbox connection,
no LLM, and it **sends nothing** — it reads a text file of emails, classifies
them with deterministic scoring rules, and drafts template replies for a
human to review. Offline, no external crates.

## What it does
- Parses email blocks separated by `---`, with `From:` / `Subject:` / `Date:`
  headers, a blank line, then the body.
- **Category:** billing, support, meeting, job, newsletter, personal, other
  (keyword-hit voting).
- **Priority:** weighted score from signals like "urgent", "ASAP", "deadline",
  "payment failed", "overdue" (positive) vs "unsubscribe", "no-reply",
  "% off" (negative), mapped to URGENT / HIGH / NORMAL / LOW, with the
  reasons printed so the score is explainable.
- **Suggested action** per category/priority, and a **draft reply template**
  personalised with the sender's first name (none for newsletters).
- Output is sorted highest-priority first, with an urgent/low summary.

## Run
```bash
cargo run                 # built-in 5-email sample inbox
cargo run -- inbox.txt    # your own file in the same block format
cargo test
```

Demo output (abridged):
```
1. [URGENT] [billing] score=...
   From: Nina Patel <billing@cloudhost.example> | Subject: URGENT: payment failed for your invoice
   Suggested action: Check the payment/invoice today, then reply confirming next step.
   Draft reply (review before sending):
     Hi Nina, ...
Summary: 1 urgent, 1 low priority (safe to defer/archive).
```

## License

AGPL-3.0-only. See [../LICENSE](../LICENSE).

## UI

Agent Console (Raylight design, same for all 20 tools): `cargo run --bin ui -- 7878`, then open http://127.0.0.1:7878 — see [UI.md](UI.md).
