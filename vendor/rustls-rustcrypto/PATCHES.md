# Local suite patches on rustls-rustcrypto 0.0.2-alpha

Base: `rustls-rustcrypto 0.0.2-alpha` as published on crates.io
(<https://github.com/RustCrypto/rustls-rustcrypto>, MIT OR Apache-2.0). The crate keeps the version
`0.0.2-alpha` so the `[patch.crates-io]` of every app matches the requirement of `craft-update` and
`local-ai` (`rustls-rustcrypto = "0.0.2-alpha"`). Every changed spot in the code carries a `fork R<n>`
comment naming its row here. Nothing else of the upstream was touched.

Drop a patch when an upstream release in use contains it. Upstream `0.1.0-pre.0` (2026-11-09) already
moved the whole crate to the next RustCrypto generation (`rsa` 0.10, `digest`/`sha2` 0.11, `p256`/`p384`
0.14, `ed25519-dalek` 3, edition 2024, MSRV 1.87) and no longer depends on `rustls-webpki`, so a rebase
on it would retire R1; it is a pre-release, and the suite has not moved to it.

| # | Since | Files | Change | Why |
|---|---|---|---|---|
| R1 | 2026-11-08 (the pure-TLS updater, first in Local Player) | `Cargo.toml`, `src/verify/{rsa,ecdsa,eddsa}.rs` | the `rustls-webpki 0.102` dependency and its `webpki/*` feature entries are gone; `use webpki::alg_id` becomes `use pki_types::alg_id`, with `rustls-pki-types` raised to `1.14`, the first release that has `alg_id` | upstream 0.0.2-alpha needed webpki 0.102 only for these DER constants, and it brought five webpki 0.102 advisories into every app's `cargo deny`. The constants have the same bytes in both crates, so no verification changes |
| R2 | 2026-11-08 | `Cargo.toml` | an empty `[workspace]` table | the app's `libs/` is in its workspace's `exclude`; without it cargo would try to fit the crate into the app's workspace |
