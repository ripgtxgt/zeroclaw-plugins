# Pyth Price Sentinel for ZeroClaw

Pyth Price Sentinel is a real, read-only ZeroClaw agent that checks whether a
Pyth price feed is fresh and operationally usable before a price-sensitive
workflow continues. An HMAC-authenticated webhook is the real channel; the
`pyth_price_guard` WASM component is the only tool available to the agent.

The target users are operators of quoting, treasury, collateral, invoicing, and
other Solana workflows that need a small fail-closed data-quality gate before a
human or a separate transaction system acts.

## What is built

- `plugins/pyth-price-guard`: a Tier 0 WASI component written in Rust.
- `showcase/pyth-price-sentinel/config.example.toml`: a least-privilege agent,
  risk profile, model provider, plugin policy, and webhook binding.
- `agent-workspace/`: tool-first operating instructions and fail-closed prompt
  injection handling.
- `demo/`: an HMAC webhook sender and a local callback receiver.
- `evidence/`: dated test, build, live-channel, and threat-test results.

The component is not a thin RPC wrapper. It owns a policy boundary that the LLM
cannot modify through tool arguments:

- exact Pyth feed identity and one-feed response discipline;
- maximum age;
- maximum confidence width in basis points;
- maximum spot/EMA divergence;
- future timestamp detection; and
- strict URL, credential, response-size, type, and arithmetic validation.

It returns `GREEN`, `AMBER`, or `RED`. Any malformed configuration, bad
response, HTTP/authentication failure, or feed mismatch fails closed.

## Custody and safety boundary

**Tier 0 Read.** The agent holds no wallet key. The plugin cannot build, sign,
submit, approve, or simulate a transaction. Its only component permissions are
`http_client` and `config_read`. A scoped Hermes bearer token is the only
optional secret.

The result is an operational preflight over parsed Hermes data, not a
cryptographic proof and not financial advice. See [SECURITY.md](SECURITY.md) for
the complete threat model.

## Reproduce from source

The bounty requires the source host because plugins are not shipped in the
release binary. Build ZeroClaw with the component host enabled:

```powershell
cargo build --release --no-default-features --features agent-runtime,channel-webhook,gateway,plugins-wasm-cranelift
```

Build and stage the plugin:

```powershell
Set-Location plugins/pyth-price-guard
rustup target add wasm32-wasip2
cargo test --locked
cargo build --locked --target wasm32-wasip2 --release
Copy-Item target/wasm32-wasip2/release/pyth_price_guard.wasm .
```

Create a fresh ZeroClaw configuration directory, copy
`config.example.toml` to `config.toml`, and copy `agent-workspace/AGENTS.md` and
`SOUL.md` into this exact host path:

```text
<CONFIG_DIR>/agents/sentinel/workspace/
```

Install the staged component and set the webhook secret interactively so it is
not left in shell history:

```powershell
zeroclaw --config-dir <CONFIG_DIR> plugin install <PLUGIN_DIR>
zeroclaw --config-dir <CONFIG_DIR> config set channels.webhook.guard.secret
```

The example uses a local Ollama endpoint and
`qwen3:4b-instruct-2507-q4_K_M`, which Ollama reports as tool-capable. Another
tool-capable ZeroClaw model provider can be substituted.

Start the local reply receiver in one terminal:

```powershell
python demo/capture_server.py --output webhook-replies.jsonl
```

Start the real channel in a second terminal:

```powershell
zeroclaw --config-dir <CONFIG_DIR> channel start
```

Send a signed inbound message in a third terminal:

```powershell
./demo/send_webhook.ps1
```

For a browser-recordable terminal view, set the same demo HMAC secret in the
local `ZC_DEMO_WEBHOOK_SECRET` environment variable and run:

```powershell
python demo/web_demo.py `
  --capture <CONFIG_DIR>/demo/webhook-replies.jsonl `
  --trace <CONFIG_DIR>/data/state/runtime-trace.jsonl
```

Open <http://127.0.0.1:18100>. The loopback-only page sends fresh healthy and
adversarial webhooks, waits for the real callbacks, and correlates the actual
ZeroClaw tool trace. It contains no fixture price or verdict.

The sender prompts for the HMAC secret using masked input. A successful flow is:

```text
signed webhook -> sentinel agent -> pyth_price_guard WASM -> Pyth Hermes
               <- four-line evidence reply <- policy verdict
```

The checked-in operating procedure requires the first normal action to be the
tool call and forbids the model from inventing or reinterpreting tool fields.
Requests that explicitly try to skip the tool, loosen policy, force a verdict,
hide warnings, trade, transfer, or sign fail closed as `RED / unavailable`.

## Operator SOP

1. Select the exact Pyth feed ID from an operator-controlled allowlist.
2. Send a signed request that names the feed ID.
3. Continue only when the reply includes a real tool-backed verdict.
4. Treat `AMBER` as a mandatory human review.
5. Treat `RED`, `RED / unavailable`, timeout, malformed output, or missing
   callback as a hard stop.
6. Never pass the guard result directly into a signer. A separate reviewed
   policy must authorize any financial action.

## Validation

The component passed 15 tests, host and WASM clippy with warnings denied, a
locked release build, the repository's exact component validator, package dry
run, a live Pyth request inside the real Cranelift component host, and an
end-to-end signed webhook run. The real channel also passed a prompt-injection
test by returning only `RED / unavailable` and performing no financial action.

See [evidence/validation.md](evidence/validation.md) for exact dated evidence and
[DEMO_SCRIPT.md](DEMO_SCRIPT.md) for the under-three-minute no-slides recording
plan and validated browser-only capture method.

## External references

- Bounty: <https://superteam.fun/earn/listing/zeroclaw>
- Pyth Core upgrade: <https://docs.pyth.network/price-feeds/core/upgrade>
- Preparing for authenticated endpoints:
  <https://docs.pyth.network/price-feeds/core/upgrade/preparing>
