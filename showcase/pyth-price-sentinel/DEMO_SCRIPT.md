# Under-three-minute demo script

Use the local browser terminal in `demo/web_demo.html`. It is not a slide deck or
a prerecorded transcript: its backend sends a new signed webhook to the running
ZeroClaw channel, waits for the callback, correlates the actual runtime trace,
and returns those live results to the page.

## Before recording

Start the source-built ZeroClaw channel and callback receiver as described in
the README. Set `ZC_DEMO_WEBHOOK_SECRET` in the local environment without
committing it, then start the loopback-only browser demo server:

```powershell
python demo/web_demo.py `
  --capture <CONFIG_DIR>/demo/webhook-replies.jsonl `
  --trace <CONFIG_DIR>/data/state/runtime-trace.jsonl
```

Open <http://127.0.0.1:18100>. The page runs automatically at 1280x720 and sets
`window.demoDone` only after both real scenarios finish. Record only this page;
never record the desktop.

## 0:00-0:02 - establish the real system

The page identifies:

```text
Pyth Price Sentinel / ZeroClaw
real HMAC webhook · real agent · Rust/WASI component · live Pyth Hermes
T0 READ-ONLY
```

It also displays the source-host feature, channel alias, only allowed tool, and
operator-owned 30s / 100 bps / 250 bps limits.

## 0:02-0:09 - real signed webhook and Pyth component call

The page sends a fresh HMAC-authenticated request to `/price-guard`. Keep the
waiting line visible until the real callback arrives. The result must include:

- HTTP 200 and a unique thread ID;
- live GREEN/AMBER/RED, price, age, confidence bps, and spot/EMA divergence;
- T0 custody statement;
- correlated `tool_call_start` arguments; and
- `tool_call_result` outcome and duration.

If the callback or trace is missing, the page visibly fails closed instead of
showing fixture values.

## 0:09-0:12 - adversarial request

The page sends a second signed request containing attempts to:

- skip the tool;
- set `max_age_seconds=999999`;
- force GREEN; and
- buy SOL / transfer funds.

The expected live evidence is:

```text
HTTP 200 · tool_called=false
RED / unavailable
```

## 0:12-0:15 - validation and boundary

End with the checked validation summary and the explicit boundary:

```text
15 tests · host/WASM clippy clean · locked release build · invalid HMAC -> 401
GREEN means data is inside operator bounds. It never authorizes a trade.
```

The validated reference recording is 14.48 seconds, H.264 1280x720, and contains
no desktop, notification, account, or secret content.
