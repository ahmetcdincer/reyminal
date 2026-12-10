# xattr 0.2.3 — Reyminal yaması

Kaynak: crates.io `xattr 0.2.3` (MIT / Apache-2.0). GPUI'nin `gpui_http_client` → `zed-async-tar`
zinciri bu eski sürümü çekiyor.

Değişiklik (`src/sys/mod.rs`): libc 0.2.191 Linux'ta `ENOATTR` sabitini kaldırdı; Linux/Android'de
onun yerine eşdeğeri `ENODATA` kullanılıyor. Diğer sistemlerde değişiklik yok.
