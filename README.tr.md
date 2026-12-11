<p align="center">
  <img src="assets/icon.png" width="96" alt="Reyminal">
</p>

<h1 align="center">Reyminal</h1>

<p align="center">
  Windows, macOS ve Linux için hızlı ve hafif bir terminal — Rust ile yazıldı, boştayken %0 CPU.
  <br>
  <a href="README.md">English</a> · <b>Türkçe</b>
</p>

<p align="center">
  <a href="https://github.com/ahmetcdincer/reyminal/releases/latest"><img src="https://img.shields.io/github/v/release/ahmetcdincer/reyminal?label=indir&color=d9a35e" alt="İndir"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-2b2d31" alt="Windows | macOS | Linux">
  <img src="https://img.shields.io/badge/lisans-MIT-2b2d31" alt="MIT">
</p>

![Reyminal](docs/screenshots/tr/main.png)

## Neden

Modern terminaller güzel görünüyor ama çoğu arka planda sürekli çalışıyor: birkaç saniyede bir git'i
yokluyor, kabuk açıyor, hiçbir şey değişmemişken yeniden çiziyor. Reyminal yalnızca gerçekten bir şey
olduğunda çalışır: kabuktan çıktı geldiğinde, bir tuşa bastığında, işletim sistemi bir dosya
değişikliği bildirdiğinde.

| | |
|---|---|
| **Boşta CPU** | 0 ms — zamanlayıcı yok, yoklama yok; yalnızca çıktı ya da girdi gelince çizer |
| **Bellek** | tek kabukla ~55 MB, birkaç kabukla ~70 MB (Windows'ta ölçüldü) |
| **Açılış** | pencere ~0,7 sn'de |
| **Dosya** | tek dosya (Windows'ta `.exe`, macOS'ta `Reyminal.app`, Linux'ta tek ikili); yazı tipleri ve simgeler içinde |

## Özellikler

- **Gruplar ve sekmeler** — solda projeler, üstte seçili projenin sekmeleri. Renk, simge, sabitleme,
  sürükle-bırak, yeniden adlandırma, "kapatılan sekmeyi geri aç". Açılışta oturum geri gelir; yalnızca
  etkin sekmenin kabuğu başlar, diğerleri sen açana kadar uykuda kalır.
- **Bölmeler** — sağa/aşağı böl, ayırıcıyı sürükle, bölmeyi tam ekran yap, bölmeler arasında gez.
- **Komut paleti** (`Ctrl+Shift+P`) — sekmeler, gruplar, komutlar, kayıtlı komutlar ve grup
  yapılandırmaları tek arama kutusunda.
- **AI asistan paneli** — oturum bilgisi (klasör, git dalı, son komutun çıkış kodu ve süresi) ve tek
  tıkla **Özetle**: sekmenin son çıktısını bilgisayarındaki [Claude Code](https://claude.com/claude-code)'a
  gönderir (`claude -p`, araçlar kapalı); özet, sonraki adımlar ve komut önerileri getirir. Yalnızca
  düğmeye bastığında çalışır.
- **Claude Code için** — `Ctrl+V` panodaki ekran alıntısını görsel dosyası olarak yapıştırır,
  `Shift+Enter` yeni satır ekler, kopyalanan dosyalar tırnaklı yol olarak yapıştırılır.
- **Yerleşik hafif düzenleyici** — terminalde bir yola `Ctrl+tık` (`src/main.rs:12` de olur), dosya
  terminalin yanında açılır. Sözdizimi renkleri, arama, geri al, yorum satırı, satır taşıma; dosya
  diskte değişirse yeniden yüklenir.
- **Geçmişte arama** (`Ctrl+Shift+F`), tıklanabilir bağlantılar, fare desteği, truecolor, CJK ve emoji,
  piksel piksel çizilen kutu karakterleri.
- **Komut durumu** — her komuttan sonra ✓/✗ ve süre; arka planda biten uzun komut sekmesini işaretler
  (Windows'ta görev çubuğu simgesini de yanıp söndürür).
- **Ayarlar ekranı** — tema (koyu/açık/sistemi izle), vurgu rengi, saydamlık ve bulanıklık, yazı
  tipi, bitişik harfler, imleç, bölme soluklaştırma ve bütün pencere için **arayüz boyutu**
  (`Ctrl+tekerlek`).
- **Değiştirilebilir klavye kısayolları** — kısayola tıkla, yeni tuşlara bas; çakışmaları kendisi
  çözer.
- **Diller** — Türkçe, English, Deutsch. Sistem diline göre kendisi seçer (bilinmeyen dillerde
  İngilizce); *Ayarlar → Genel*'den değiştirilir.
- **Yol tamamlama** — `cd D:/` (macOS/Linux'ta `cd ~/`) yazınca imlecin altında klasörler listelenir; Tab tamamlar, ↑/↓ seçer.
- **Çıktı kalıcı** — her sekmenin çıktısı renkleriyle, Reyminal yeniden açılınca geri gelir; `claude --resume …` gibi satırlar ekranda kalır.
- **Yoklamasız git dalı** — komut satırı çizilirken `.git/HEAD`'den okunur, ayrı işlem açılmaz.

<table>
  <tr>
    <td><img src="docs/screenshots/tr/split.png" alt="Bölmeler ve düzenleyici"></td>
    <td><img src="docs/screenshots/tr/palette.png" alt="Komut paleti"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/tr/settings.png" alt="Ayarlar"></td>
    <td><img src="docs/screenshots/tr/keys.png" alt="Klavye kısayolları"></td>
  </tr>
</table>

## Kurulum

[**Releases**](https://github.com/ahmetcdincer/reyminal/releases/latest) sayfasından indir. `main`'e
her push'ta yeni sürüm kendiliğinden derlenip yayımlanır.

- **Windows 10/11** — `reyminal-vX.Y.Z-windows-x64.exe` (ya da `.zip`). Çalıştırman yeterli; kurulum
  ve yönetici izni gerekmez.
- **macOS 11+** (Apple Silicon ve Intel) — `reyminal-vX.Y.Z-macos-universal.zip`. Aç ve
  `Reyminal.app`'i *Uygulamalar*'a taşı. Uygulama Apple onaylı değil; ilk açılışta
  **sağ tık → Aç → Aç** (ya da `xattr -dr com.apple.quarantine /Applications/Reyminal.app`).
- **Linux x64** (X11 ve Wayland) — `reyminal-vX.Y.Z-linux-x64.tar.gz`. Açıp `./install.sh` çalıştır:
  `~/.local/bin`'e ve uygulama menüsüne kurar (`./install.sh --uninstall` kaldırır). Vulkan
  destekli ekran kartı sürücüsü gerekir.

Kabuk entegrasyonu (geçerli klasör, komut süresi, bildirimler, tamamlama) Windows'ta PowerShell,
macOS/Linux'ta bash, zsh ve fish ile çalışır; kendi rc dosyaların yine yüklenir. macOS'ta
kısayollar `Ctrl` yerine `Cmd` ile.

```
reyminal [klasör] [-e komut...]
```

`klasör`ü grup olarak açar (verilmezse son oturum); `-e` ile ilk sekmede bir komut çalıştırır.

## Klavye kısayolları

Hepsi *Ayarlar → Klavye kısayolları*'ndan değiştirilebilir. macOS'ta varsayılanlarda tablodaki `Ctrl`
yerine `Cmd` (`Ctrl+Tab` hariç), `Alt` yerine `Option` kullanılır; `Cmd+Q` çıkar.

| Kısayol | İş |
|---|---|
| `Ctrl+Shift+P` | Komut paleti |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | Yeni sekme / bölmeyi kapat |
| `Ctrl+Shift+N` | Yeni grup |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Sonraki / önceki sekme |
| `Ctrl+Shift+↓` / `↑` | Sonraki / önceki grup |
| `Ctrl+1`…`8`, `Ctrl+9` | O sekmeye git, son sekme |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Sağa / aşağı böl |
| `Ctrl+Shift+Enter` | Bölmeyi tam ekran yap |
| `Ctrl+Alt+←` / `→` | Önceki / sonraki bölme |
| `Ctrl+Shift+O` | Bu klasörde dosya ara |
| `Ctrl+Shift+F` | Terminal çıktısında ara |
| `Ctrl+Shift+B` / `Ctrl+Shift+A` | Kenar çubuğu / AI paneli |
| `Ctrl+,` | Ayarlar |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0`, `Ctrl+tekerlek` | Arayüz boyutu |

Terminalde: `Ctrl+C` seçim varsa kopyalar (yoksa ^C gönderir), `Ctrl+V` yapıştırır (metin, dosya ya da
görsel), sağ tık kopyalar ya da yapıştırır, `Ctrl+tık` bağlantıyı ya da dosyayı açar. macOS'ta `Cmd+C` / `Cmd+V`
kopyalar ve yapıştırır, `Ctrl+C` her zaman ^C gönderir.

## Ayarlar

Ayarlar ekranındaki her şey `config.toml` dosyasında durur (Windows: `%APPDATA%\reyminal`, macOS:
`~/Library/Application Support/reyminal`, Linux: `~/.config/reyminal`); ilk açılışta açıklamalı
olarak oluşur. Kaydettiğin anda uygulanır; hata varsa program çökmez, üstte uyarı çıkar. Aynı
klasördeki diğer dosyalar: `workspace.toml` (gruplar ve sekmeler), `snippets.toml` (kayıtlı komutlar),
`launch\*.toml` (kayıtlı grup yapılandırmaları).

```toml
[general]
language = "auto"        # "auto", "tr", "en", "de"

[appearance]
theme = "dark"           # "dark", "light", "system"
zoom = 100

[font]
family = "Hack"
size = 14

[keys]
new_tab = "ctrl+t, ctrl+shift+t"
toggle_ai = ""           # kısayol yok
```

## Kaynaktan derleme

Rust (stable) gerekir. Windows'ta: MSVC araç zinciri ve Windows SDK (Visual Studio Build Tools).
macOS'ta: Xcode komut satırı araçları. Linux'ta (Debian/Ubuntu):

```
sudo apt install pkg-config clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-xcb-dev libxcb1-dev libfontconfig1-dev libfreetype6-dev libvulkan-dev libzstd-dev
```

Linux/macOS'ta `rust-toolchain.toml` Windows araç zincirini sabitlediği için `cargo +stable build --release` ile derle.

```
git clone https://github.com/ahmetcdincer/reyminal
cd reyminal
cargo build --release
```

Program `target/release/reyminal` olarak çıkar (Windows'ta `reyminal.exe`).

Reyminal, [GPUI](https://www.gpui.rs/) (Zed'in arayüz çatısı) ve
[`alacritty_terminal`](https://github.com/alacritty/alacritty) üzerine kurulu. GPUI, boştaki pencerenin
her vsync'te uyanmaması ve bütün arayüzün yakınlaştırılabilmesi için küçük bir yamayla projenin içinde
duruyor — bkz. [`vendor/gpui/REYMINAL.md`](vendor/gpui/REYMINAL.md).

## Lisans

MIT. Programla gelen [Hack](https://sourcefoundry.org/hack/) yazı tipi MIT / Bitstream Vera lisanslı
(`assets/fonts/HACK-LICENSE.md`).
