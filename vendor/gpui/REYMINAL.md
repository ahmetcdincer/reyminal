# GPUI 0.2.2 — Reyminal yaması

Kaynak: crates.io `gpui 0.2.2` (Apache-2.0, Zed Industries). `examples/` ve `tests/` çıkarıldı.

## Değişiklikler

Hepsi `Reyminal yaması` yorumuyla işaretli, yalnızca Windows'u etkiler:

- `src/platform/windows/vsync.rs`: `request_vsync_frames()` ve `wait_for_frame_demand()`.
- `src/platform/windows/platform.rs`: vsync döngüsü her turda önce talep bekler.
- `src/window.rs`: pencere kirlendiğinde (`invalidate_view`, `set_dirty(true)`, yeni pencere)
  ve `on_next_frame` çağrıldığında talep gönderilir.

Neden: özgün sürüm, değişiklik olmasa da pencereyi her vsync'te (60-144 Hz) uyandırıyor;
boştayken bir çekirdeğin ~%1'ini harcıyordu. Yamayla boşta CPU ≈ 0.
