# Superteam submission fields

## Title

Pyth Price Sentinel - fail-closed T0 price-data gate for ZeroClaw

## Short description

A real HMAC webhook ZeroClaw agent that calls a Rust/WASI Pyth guard and blocks
stale, uncertain, divergent, mismatched, malformed, or prompt-manipulated price
inputs before any price-sensitive Solana workflow continues.

## Submission URL

https://discord.com/channels/1472154792351760419/1527427886410109029/1529694489285758999

## Code

https://github.com/ripgtxgt/zeroclaw-plugins/tree/feat/pyth-price-guard

## Video

https://github.com/ripgtxgt/zeroclaw-plugins/blob/feat/pyth-price-guard/showcase/pyth-price-sentinel/demo/pyth-price-sentinel-demo.mp4

## Notes

- Custody tier: T0 Read; no keys, signing, transactions, trading, or fund
  movement.
- Real channel: HMAC-authenticated ZeroClaw webhook.
- Real job: live Pyth data-quality preflight for Solana operators.
- Real host: built from source with `plugins-wasm-cranelift`.
- Reproduction, SOP, threat model, config, skills/instructions, and dated
  validation evidence are included in the code repository.
