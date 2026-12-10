# alacritty_terminal 0.26.0 — Reyminal yaması

Kaynak: crates.io `alacritty_terminal 0.26.0` (Apache-2.0). `tests/` çıkarıldı.

## Değişiklik

- `src/tty/mod.rs`: `Options::inherit_cursor` (yalnızca Windows).
- `src/tty/windows/conpty.rs`: `CreatePseudoConsole` bu ayar açıkken
  `PSEUDOCONSOLE_INHERIT_CURSOR` ile çağrılır.

Neden: önceki oturumun çıktısı ekrana geri basıldığında ConPTY açılışta ekranı temizleyip
imleci sol üste alıyordu; çıktı geçmişe kayıyor, yeni komut satırı boş ekranın en üstünde
çıkıyordu. Bayrakla ConPTY imlecin yerini (DSR ile) sorup oradan devam ediyor.
