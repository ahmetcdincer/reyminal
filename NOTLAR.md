# Reyminal — Başlangıç Notları

> 9 Aralık 2026 konuşmasının dökümü: Warp'ın yol açtığı CPU sorunu, teşhis, alternatifler ve kendi terminalimizi Rust ile yazma fikri.

---

## 1. Sorun

CPU birden **%100**'e çıkıyor, 1-2 saniye sonra normale dönüyor ve bu sürekli tekrarlanıyordu.

### Sistem
- Windows 11 Pro (Türkçe), 16 mantıksal çekirdek
- O sırada açık olanlar: Warp (17 PowerShell sekmesi), Chrome, Discord, Figma, Spotify, Taskbaroque, VS Code, Claude Code oturumları

## 2. Teşhis

### Ölçüm yöntemi
- `Get-Counter` Türkçe Windows'ta İngilizce sayaç adlarını tanımadığı için boş döndü. Onun yerine WMI sınıfları kullanıldı:
  - `Win32_PerfFormattedData_PerfOS_Processor` (toplam CPU)
  - `Win32_PerfFormattedData_PerfProc_Process` (işlem bazında; System ve Defender gibi korumalı işlemler de dahil)
- 3 dakika boyunca CPU %40'ı geçtiğinde en çok yükleyen 6 işlem kaydedildi.
- Ayrıca 250 ms aralıkla `Win32_Process` taranıp yeni açılan her işlem, onu başlatan işlemle (ebeveyn) ve komut satırıyla birlikte kaydedildi.

### Bulgular

Zirveler **tam 30 saniyede bir** geliyor:

| Saat | CPU | O anda en çok yükleyen |
|---|---|---|
| 12:26:53 | %100 | 6+ yeni `powershell.exe` |
| 12:27:23 | %99 | 6+ yeni `powershell.exe` |
| 12:27:53 | %100 | 6+ yeni `powershell.exe` |
| 12:28:23 | %100 | 6+ yeni `powershell.exe` |
| 12:28:53 | %100 | 6+ yeni `powershell.exe` |
| 12:29:24 | %100 | `powershell.exe` + MsMpEng (Defender) |

Yeni açılan işlemlerin ebeveyni her seferinde `warp.exe`. Çalıştırdıkları komutlar:

```
powershell.exe -NoProfile -c "$env:GIT_OPTIONAL_LOCKS = 0; git -c diff.autoRefreshIndex=false diff --shortstat HEAD ..."
powershell.exe -NoProfile -c "$env:GIT_OPTIONAL_LOCKS = 0; git symbolic-ref --short HEAD ..."
```

Bunların hemen ardından `warp.exe` birkaç tane `gh.exe` (GitHub CLI) çağrısı yapıyor, onlar da `git.exe` ve `ssh.exe` başlatıyor.

### Sonuç
- Warp, komut satırındaki git bilgisini (dal adı, değişen satır sayısı) güncel tutmak için **her sekme için 30 saniyede bir** yeni PowerShell işlemleri başlatıyor.
- PowerShell'in her açılışı pahalı bir iş. Defender da yeni açılan her işlemi tarıyor (MsMpEng).
- 17 sekme açık olunca 16 çekirdeğin hepsi 1-2 saniyeliğine doluyor.
- Diğer programlar (Chrome, Discord, Figma, Spotify, Taskbaroque) zirve anlarında %1-8 arasında kaldı; sorun onlarda değil.
- Warp'ın uzun süre açık kalan 17 sekmesinin her biri açıldığından beri yaklaşık 107 sn CPU zamanı harcamıştı.

### Hızlı çözümler
1. Kullanılmayan Warp sekmelerini kapatmak (etkisi hemen görülür).
2. Warp → Settings → Appearance → Prompt bölümünden git ve GitHub bilgisini kaldırmak.
3. Warp'ı tamamen kapatıp yeniden açmak.
4. **Uygulanan kalıcı çözüm:** `%LOCALAPPDATA%\warp\Warp\config\settings.toml` içinde
   `should_render_cli_agent_toolbar = false` ve `honor_ps1 = true`. Warp'ın başlattığı işlem sayısı
   70 saniyede 35'ten 1'e indi. Yedek: aynı klasörde `settings.toml.yedek-2026-12-09`.

---

## 3. Warp'a Alternatifler (Windows)

| Program | Neye benzer | Kimin için |
|---|---|---|
| **Windows Terminal** | Sekmeli, hafif, tema ve bölünmüş panel desteği var | Windows 11'de zaten yüklü; en hafif seçenek |
| **Wave Terminal** | Warp'a en yakın: modern arayüz, yapay zekâ, dosya ve web önizleme | Warp'ın özelliklerini özleyecek olanlar |
| **WezTerm** | GPU ile çizen, çok hızlı, ayarları tek bir Lua dosyasında | Ayar kurcalamayı sevenler |
| **Tabby** | Güzel arayüz, SSH ve seri port bağlantılarını yönetebiliyor | Sık sık sunuculara bağlananlar |

Komut satırında git bilgisi görmek için **Starship** ya da **Oh My Posh** eklenebilir. Bunlar git bilgisini yalnızca komut satırı çizilirken okur; Warp gibi arka planda sürekli sorgulamaz.

---

## 4. Fikir: Kendi Terminalimiz — Rust ile, Warp tarzı

Warp da Rust ile yazılmış ama arkasında yıllardır çalışan büyük bir ekip var; birebir kopyası gerçekçi değil. Bizim hedefimiz, **kullandığımız kısmı kapsayan kişisel bir terminal** ve bugünkü sorunu baştan doğru çözmesi.

### Neden mantıklı
- Git bilgisini programın içinden (`gix` / gitoxide ile) okuruz, ayrı bir işlem başlatmayız. Dosya izleyiciyle (`notify`) yalnızca bir değişiklik olduğunda güncelleriz; 30 saniyede bir sorgu olmaz, CPU zirvesi de olmaz.
- Görünüm ve özellikler tamamen bizim elimizde.

### Zor kısımlar ve kullanılacak kütüphaneler

| Konu | Açıklama | Aday kütüphaneler |
|---|---|---|
| Terminal emülasyonu | Renk kodlarını ve imleç hareketlerini işlemek, `vim`/`htop` gibi tam ekran programları doğru çizmek | `alacritty_terminal`, `wezterm-term`, `vte` |
| Windows'ta kabuğa bağlanma | ConPTY üzerinden kabuğu çalıştırmak | `portable-pty` |
| Çizim | GPU ile hızlı ve düzgün yazı çizimi | `wgpu`, `cosmic-text` / `glyphon` |
| Pencere | Pencere oluşturma ve klavye/fare olayları | `winit` |
| Git bilgisi | Ayrı işlem başlatmadan okumak | `gix` (gitoxide), `notify` |
| Bloklar (Warp tarzı) | Her komut ve çıktısını ayrı kutuda göstermek; kabuğun her komutun başını ve sonunu işaretlemesi gerekir | OSC 133 shell integration |

### İki yol

| | Saf Rust (wgpu) | Tauri + xterm.js |
|---|---|---|
| Hız / kaynak kullanımı | En iyisi | İyi (WebView kullanır) |
| İlk çalışan sürüm | Daha geç çıkar | Çok çabuk çıkar |
| Arayüz kolaylığı | Zor (her şey elle çizilir) | Kolay (HTML/CSS) |
| Warp'a benzerlik | Warp'ın kendi yolu | Wave Terminal'in yolu |

### Önerilen plan (saf Rust)
1. **Temel:** pencere, tek sekme, PowerShell'e bağlanma (ConPTY), renkler, kaydırma, kopyala-yapıştır.
2. **Sekmeler, panel bölme, tema/ayar dosyası.**
3. **Git ve dizin bilgisi çubuğu:** dosya değişince güncellenir, sürekli sorgu yok.
4. **Bloklar:** her komut ayrı kutuda; kutuyu kopyalama ve yeniden çalıştırma.
5. **İleride:** komut tamamlama, yapay zekâ entegrasyonu.

Birinci adım tek başına bile günlük kullanılabilir bir terminal demek.

### Kararlar (9 Aralık 2026)
- [x] **Yol:** saf Rust, arayüz çatısı **GPUI** (Zed'in çatısı; Zed'in terminali de GPUI + `alacritty_terminal`). Yedek: iced.
- [x] **Claude:** sekmede `claude` yazınca Claude Code eksiksiz çalışacak — giriş akışı dahil (tarayıcıda bağlantı açılır, kod yapıştırılır). Ayrı bir API paneli şart değil.
- [x] **Oturum = proje klasörü**, Warp'taki gibi.
- [x] **Olmazsa olmazlar:** sekmeler, tema + ayar dosyası, git bilgi çubuğu.
- [x] **Öncelik:** az kaynak tüketsin, yormasın, görsel olarak güzel olsun.

### Görsel hedef
Koyu zemin, turkuaz/mor vurgular, yuvarlatılmış kartlar. Solda oturum listesi (proje + dal), üstte sekmeler,
ortada bloklar ve durum rozetleri, altta komut kutusu, daraltılabilir yan paneller.

### Kurallar
- Boştayken CPU ≈ %0: yalnızca PTY çıktısı ya da kullanıcı girdisi gelince yeniden çizilir.
- Hiçbir bilgi için ayrı işlem başlatılmaz, hiçbir şey belli aralıklarla sorgulanmaz.
- Claude Code, vim gibi etkileşimli bir program çalışırken alt komut kutusu kenara çekilir; tuşlar doğrudan terminale gider.

### Durum — 1. adım (9 Aralık 2026)
Çalışan: kendi başlık çubuğu (Snap Layouts dahil), PowerShell (ConPTY), 256 renk + truecolor,
kalın/altı çizili/ters, Türkçe karakterler, CJK ve emoji, kutu ve blok karakterleri (kendimiz çiziyoruz),
kaydırma, fare ile seçme (çift tık: kelime, üç tık: satır), kopyala/yapıştır, bracketed paste,
Ctrl+tık ile bağlantı açma (satıra bölünmüş URL dahil), odak bildirimi, fare raporlama (SGR).
Claude Code içinde açılıyor, renkleri ve maskotu doğru görünüyor.

Ölçümler (sürüm derlemesi): pencere 730 ms'de açılıyor, bellek ~55 MB, **boşta CPU 0 ms / 20 sn**.
Boşta sıfır CPU için GPUI yamalandı → `vendor/gpui/REYMINAL.md`.

Kısayollar: Ctrl+C (seçim varsa kopyalar, yoksa ^C), Ctrl+Shift+C, Ctrl+V / Ctrl+Shift+V,
sağ tık (seçim varsa kopyalar, yoksa yapıştırır), Shift+PageUp/PageDown, Shift+Enter (yeni satır).

Kullanım: `reyminal [klasör] [-e komut]`

Eksik / sonraya: italik yazı tipi, kitty klavye protokolü, imleç yanıp sönmesi (bilerek yok).

### Durum — 2. adım (9 Aralık 2026)
- **Warp modeli:** her oturum bir terminaldir. "+" / Ctrl+Shift+T hemen ev klasöründe terminal açar,
  `cd` ile gezilir. Oturumun adı/rengi kabuğun o anki klasörünü takip eder (PowerShell komut satırına
  eklenen OSC 9;9 bildirimi, `src/shell.rs`). Sol çubuk ve üst sekmeler aynı listeyi gösterir.
- Liste son klasörleriyle `%APPDATA%\reyminal\sessions.toml`'da saklanır; yeniden açılınca yalnızca
  etkin oturumun kabuğu başlar, diğerleri "uykuda" kalır. `exit` ya da × oturumu kapatır;
  son oturum kapanınca uygulama kapanır.
- Düzeltme: kök öğedeki odak takibi başlık çubuğu tıklamalarını yutuyordu (sürükleme, küçült,
  büyüt, kapat çalışmıyordu). Kaldırıldı; hepsi test edildi.
- **Ayarlar**: `%APPDATA%\reyminal\config.toml` (ilk açılışta açıklamalı olarak oluşur) — yazı tipi,
  boyut, satır yüksekliği, kabuk, renkler. Kaydedince anında uygulanır; hatalıysa üstte kırmızı uyarı çıkar.
- Ölçüm: 3 kabuk açıkken bellek ~71 MB, boşta CPU 0 ms / 10 sn.

### Durum — 2b: gruplar (9 Aralık 2026)
- **Sol = gruplar, üst = seçili grubun sekmeleri.** Bir grubun içinde farklı klasörlerde istediğin kadar
  terminal açılır. Grup adı, elle verilmediyse ilk sekmenin klasörüdür. Durum artık
  `%APPDATA%\reyminal\workspace.toml`'da.
- **Sağ tık menüsü** (gruplarda ve sekmelerde; grupta "⋯" düğmesi de var): renk, simge, yeniden adlandır
  (çift tık da olur), sabitle, sola/sağa veya yukarı/aşağı taşı, bu sekmeyle yeni grup, klasör / dal /
  başlık / oturum çıktısı kopyala, yapılandırma olarak kaydet (`%APPDATA%\reyminal\launch\*.toml`,
  aramadan geri açılır), kapat, diğerlerini kapat. Orta tık sekmeyi kapatır.
- **Arama çubuğu** (üstte; Ctrl+Shift+P): sekmeler, komutlar, kayıtlı yapılandırmalar. Ok tuşları + Enter.
- **AI Asistan paneli** (sağda; Ctrl+Shift+A ya da sekme çubuğundaki "✦ AI"): oturum bilgisi (klasör,
  git dalı), hızlı işlemler (git status / pull / log, yeni sekme, klasör kopyala, ayarlar). Daraltılınca
  ince bir şerit kalır. Claude ile özet/sonraki adımlar henüz yok (B aşaması).
- **Git dalı** `.git/HEAD`'den okunur; ayrı işlem yok, zamanlayıcı yok — her komut satırında tazelenir.
- Ölçüm: boşta CPU 0 ms / 15 sn, bellek ~65 MB.
- "Share session" (Warp sunucusu gerektiriyor) yerine "oturum çıktısını kopyala" var.

| Kısayol | İş |
|---|---|
| Ctrl+Shift+T / Ctrl+Shift+W | Yeni sekme / bölmeyi (son bölmeyse sekmeyi) kapat |
| Ctrl+Shift+N | Yeni grup |
| Ctrl+Tab / Ctrl+Shift+Tab | Sonraki / önceki sekme |
| Ctrl+Shift+↑ / ↓ | Önceki / sonraki grup |
| Ctrl+1…8, Ctrl+9 | O sekmeye git, son sekme |
| Ctrl+Shift+P | Arama / komut paleti |
| Ctrl+Shift+O | Bu klasörde dosya ara ve aç |
| Ctrl+Shift+F (terminalde) | Terminal çıktısında ara |
| Ctrl+Shift+D / Ctrl+Shift+E | Sağa / aşağı böl |
| Ctrl+Shift+Enter | Bölmeyi tam ekran yap / geri al |
| Ctrl+Alt+← / → | Önceki / sonraki bölme |
| Ctrl+tık (terminalde) | Bağlantıyı ya da dosya yolunu aç |
| Ctrl+Shift+B / Ctrl+Shift+A | Sol çubuğu / AI panelini daralt |
| Ctrl+tekerlek, Ctrl+= / Ctrl+- / Ctrl+0 | Yazı boyutu (geçici) |

### Durum — B: AI paneli (9 Aralık 2026)
- **Özetle** düğmesi sekmenin son çıktısını (en fazla 160 satır) senin `claude` kurulumuna gönderir
  (`claude -p`, araçlar kapalı: Claude hiçbir şey çalıştıramaz, yalnızca okur). Gelenler:
  **Özet**, işaretlenebilir **Sonraki adımlar**, **Hızlı işlemler**'in başında ✦ ile Claude'un önerdiği
  komutlar (ad + komut görünür; yalnızca tıklarsan terminale yazılır).
- Yalnızca düğmeye basınca çalışır; arka planda hiçbir şey yok. Yanıt ~5-15 sn.
- Model `config.toml` → `[ai] model = "haiku"` (az kota; "sonnet"/"opus" da olur).
- Araştırma notu: Warp'ın istemci kodu açık (github.com/warpdotdev/warp) ama **AGPL**. Karar: kodu
  kopyalamıyoruz, yalnızca özellikleri benzetiyoruz.

### Durum — C + D: dosyalar ve bölmeler (9 Aralık 2026)
- **Bölmeler:** her sekme bir bölme ağacı. Ctrl+Shift+D sağa, Ctrl+Shift+E aşağı böler (yeni
  terminal aynı klasörde). Ayırıcı fareyle sürüklenir, oranlar kaydedilir. Ctrl+Shift+Enter odaktaki
  bölmeyi tam ekran yapar. Ctrl+Alt+←/→ bölmeler arasında gezer. Ctrl+Shift+W bölmeyi kapatır
  (son bölmeyse sekmeyi). Sekmenin sağ tık menüsünde: sağa/aşağı böl, bölmeyi yeniden adlandır,
  bölme başlığını kopyala, bölmeyi kapat, kapatılan sekmeyi geri aç.
- **Dosyalar** (`src/editor.rs`): hafif düzenleyici, yalnızca görünen satırları çizer.
  - Açma: terminalde **Ctrl+tık** (`src/main.rs:12`, `main.rs(12,5)` da olur), arama çubuğunda dosya
    adı yazmak, **Ctrl+Shift+O** (bu klasörde dosya ara), paletten "Dosya aç (gezgin)…".
    Sekmede tek terminal varsa dosya sağına bölme olarak, yoksa yeni sekmede açılır.
  - Düzenleme: seçim (fare/Shift), Ctrl+A/C/X/V (seçim yoksa bütün satır), Ctrl+Z/Y, Ctrl+S,
    Ctrl+F arama (F3/Shift+F3), Ctrl+/ yorum, Ctrl+D satır çoğalt, Alt+↑/↓ satır taşı, Tab/Shift+Tab
    girinti, akıllı Home, otomatik girinti. Sözdizimi renkleri: Rust, C/JS/TS/Go/C#…, Python,
    PowerShell, TOML/JSON/YAML, SQL, Markdown (`src/syntax.rs`).
  - Disk değişikliği (ör. Claude Code dosyayı düzenledi) bölmeye odaklanınca fark edilir ve yeniden
    yüklenir — izleyici/zamanlayıcı yok. Kaydedilmemiş dosya kapatılırken sorar.
  - "Ayarları aç" artık config.toml'u Reyminal içinde açar; kaydedince ayarlar anında uygulanır.
- **Komut durumu:** PowerShell kancası her komuttan sonra çıkış kodunu, süreyi ve komutu bildirir
  (OSC 6973, geçmişten okunur; ek işlem yok). Sekmede ✓/✗, AI panelinde "Son komut" satırı
  (yeniden çalıştır / kaydet düğmeleri). 10 sn'den uzun süren komut arka planda bitince sekme ve
  grup kartında mor nokta çıkar; pencere arkadaysa görev çubuğu simgesi yanıp söner.
- **Kayıtlı komutlar** (`%APPDATA%\reyminal\snippets.toml`): AI panelindeki ☆ ile eklenir, arama
  çubuğunda adıyla bulunup çalıştırılır; "Kayıtlı komutları düzenle" dosyayı açar.
- **Sekme sürükle-bırak:** sekmeyi sekme çubuğunda sürükleyip yeniden sırala; soldaki bir grup
  kartına bırakırsan o gruba taşınır (boşalan grup kapanır).
- **Terminalde arama** (Ctrl+Shift+F): bütün geçmişte arar (büyük harf yazmadıkça harf
  duyarsız), görünen eşleşmeleri boyar; Enter/↑ daha eski, ↓ daha yeni eşleşme, Esc kapatır.
- Ölçüm: boşta CPU 0 ms / 12 sn, bellek ~65 MB. `cargo clippy` temiz.

### Ayarlar ve görünüm
- Başlık çubuğundaki dişli (ya da arama çubuğunda "Ayarlar") ayarlar ekranını açar: yazı tipi,
  yazı boyutu, satır aralığı, kabuk, AI modeli, vurgu rengi. Seçim config.toml'a yazılır (yorumlar
  korunur) ve hemen uygulanır. "Gelişmiş: config.toml" dosyanın kendisini açar.
- Arayüz renkleri sadeleştirildi: nötr griler, vurgu logodaki turuncunun yumuşak tonu; parıltı
  ve renk geçişleri yok. Grup renkleri düşük doygunlukta.
- Çökme olursa nedeni `%APPDATA%\reyminal\crash.log` dosyasına yazılır.

### Görünüm ayarları (⚙ → Görünüm)
- Tema: Koyu / Açık (önizlemeli kartlar), "Windows ile eşitle" (Windows'un tema değişikliği
  olayını dinler, yoklama yok), vurgu rengi.
- Pencere: saydamlık kaydırıcısı (30-100), arka plan efekti Yok / Bulanık.
- Bölmeler: etkin olmayanları soluklaştır, odak fareyi izlesin.
- Metin: yazı tipi (Hack programa gömülü, `assets/fonts`, MIT/Bitstream Vera lisansı; "tüm
  sistem yazı tipleri" listesi), kalınlık, boyut, satır aralığı, bitişik harfler.
- İmleç: blok / çubuk / alt çizgi, yanıp sönme (yalnız odaktaki terminalde, 530 ms; kapalıyken
  zamanlayıcı yok).
- Sekmeler: durum göstergeleri, kapatma düğmesi solda/sağda, yeni sekme etkin sekmenin rengini
  alsın.
- Tam ekran uygulamalar: vim/htop gibi programlarda ayrı kenar boşluğu.

### Arayüz yakınlaştırma
Ctrl+tekerlek (her yerde), Ctrl+= / Ctrl+- / Ctrl+0 ya da Ayarlar → Görünüm → Arayüz boyutu:
sol çubuk, sekmeler, terminal, AI paneli birlikte büyür (%50-%200, seviyeler 50/67/75/80/90/
100/110/125/150/175/200). GPUI yaması: `Window::set_ui_zoom` çizim ölçeğini çarpar, mantıksal
pencere boyutunu böler ve platformdan gelen fare konumlarını geri çevirir
(`vendor/gpui/src/window.rs`, "Reyminal yaması"). Değer `[appearance] zoom` olarak kaydedilir
(art arda tekerlekte 700 ms sonra tek yazma).

### Klavye kısayolları
(Ayarlar Warp'taki gibi ana alanda açılır: solda kategoriler, "Terminale dön" ya da Esc ile çıkılır.)
Ayarlar → Klavye kısayolları (paletten de açılır): bütün komutlar kategorili listelenir, aranır.
Kısayola tıkla → yeni tuşlara bas (Esc vazgeçer, Backspace kaldırır). Tuş başka komuttaysa oradan
alınır ve not düşülür. Değişiklikler `[keys]` altına yazılır (`new_tab = "ctrl+t, ctrl+shift+t"`,
`""` = kısayol yok); satırdaki ↺ varsayılana döndürür. Tablo `src/keymap.rs`; palet ve sekme
üzerindeki ipuçları da buradan gelir. Terminalin kendi tuşları (Ctrl+Shift+C/V, Ctrl+V görsel)
sabit.

### Görsel yapıştırma
Ctrl+V: panoda görsel varsa `%TEMP%\reyminal-pano\gorsel-*.png` olarak kaydedilir ve yolu
yapıştırılır; Claude Code bunu görsel eki yapar. Ekran alıntısı araçlarının koyduğu bit eşlem
(DIB) de PNG'ye çevrilir. Gezginden kopyalanan dosyaların yolları tırnaklı yapıştırılır.
Bir günden eski geçici görseller bir sonraki yapıştırmada silinir.

### Dil (Türkçe / English / Deutsch)
`src/i18n.rs`: metin çağrıldığı yerde üç dilde yazılır, `t("Ayarlar", "Settings", "Einstellungen")`.
`[general] language = "auto"` iken Windows arayüz dili (GetUserDefaultUILanguage) kullanılır;
Türkçe ya da Almanca değilse İngilizce. Ayarlar → Genel → Arayüz dili; değişiklik anında uygulanır.
İlk açılışta yazılan config.toml da sistem diline göre (tr/de/en) yorumlanır. AI "Özetle" yanıtı
arayüz dilinde gelir.

### Release (GitHub Actions)
`.github/workflows/release.yml`: main'e her push'ta (yalnızca *.md / docs değişmediyse) clippy +
test + release derlemesi; `v{major}.{minor}.{n}` etiketiyle GitHub Release (exe, zip, SHA256SUMS).
major.minor Cargo.toml'dan, yama numarası önceki etiketlerden artar. Elle `vX.Y.Z` etiketi de olur.
`ci.yml`: PR ve diğer dallarda clippy + test. README görselleri `docs/screenshots/{en,tr}`
(ayrı `APPDATA` ile açılan deneme ortamında alındı).

### Terminal çıktısı kalıcı (önceki oturum)
Her terminal bölmesinin çıktısı renkleriyle `%APPDATA%\reyminal\history\<kimlik>.ans`'e yazılır
(son 3000 satır): her komut bittiğinde (OSC 9;9 komut satırı bildirimi) ve pencere kapanırken
(`on_window_should_close`). Kimlik `workspace.toml`'da bölmenin yanında durur. Sekme açılınca
kayıt kabuktan önce ekrana basılır, altına "── önceki oturum · tarih ──" çizgisi gelir.
ConPTY normalde açılışta ekranı temizlediği için `alacritty_terminal` yamalandı
(`vendor/alacritty_terminal/REYMINAL.md`): `PSEUDOCONSOLE_INHERIT_CURSOR` ile kabuk imlecin
olduğu yerden başlar. Tam ekran uygulama (vim) açıksa o an kayıt yapılmaz. Kayıtlı
yapılandırmalar kimlik taşımaz; hiçbir bölmeye ait olmayan kayıtlar açılışta silinir.

### Yol tamamlama
`cd D:/` gibi yazarken imlecin altında klasör/dosya listesi (`src/complete.rs`). Tab kabul,
↑/↓ seç (seçildiyse Enter da kabul), Esc kapat. Komut satırı ekrandan okunur: kabuk yeni komut
satırı bildirince satırın başı ilk tuşta kaydedilir. Gizli/sistem öğeleri ad yazılınca çıkar.

### Logo
`assets/` içinde: `icon.png` (terminal işareti), `logo.png` (işaret + yazı, başlık çubuğu),
`reyminal.ico` (exe ve görev çubuğu simgesi, `build.rs` ile exe'ye gömülür). Kaynak görsel:
masaüstündeki "ChatGPT Görseli 9 Ara 2026 16_03_43.png".

### Sıradaki aşamalar
- ~~B~~ ✅ (yukarıda)
- ~~C~~ ✅
- ~~D~~ ✅
- Değişen dosya sayısı (git), italik yazı tipi, kitty klavye protokolü.

### Yol haritası (güncel)
1. **Çekirdek:** pencere, tek terminal, ConPTY, Claude Code testleri (giriş, yapıştırma, Shift+Enter, renkler)
2. Sekmeler, oturum kenar çubuğu, `config.toml` + tema (canlı yükleme), daraltılabilir paneller
3. Git bilgisi (`gix` + `notify`)
4. Bloklar, rozetler, alt komut kutusu (OSC 133)
5. Ctrl+K komut paleti, (isteğe bağlı) yapay zekâ paneli
6. Dosya sekmeleri, snippet'ler, ortamlar, bildirimler
