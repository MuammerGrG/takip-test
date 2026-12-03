# Takip ekranı ses testi sunucusu

Siparişmatik takip ekranına benzeyen yerel bir test sitesi. Amaç: TV'deki ses sorununun **siteden** mi yoksa **TV tarayıcısından** mı kaynaklandığını ayırmak.

## Çalıştırma

**Linux (hazır dosya):**
```
chmod +x takip-test-linux
./takip-test-linux
```

**Windows / Linux (kaynak koddan, Rust kurulu olmalı):**
```
cargo run --release
```

Port doluysa başka port ver: `./takip-test-linux 8081` ya da `cargo run --release -- 8081`

Açılınca terminalde iki adres yazar:
- **Panel (bilgisayarda aç):** `http://<ip>:8080/`
- **TV ekranı (TV tarayıcısında aç):** `http://<ip>:8080/tv`

Windows güvenlik duvarı sorarsa **Özel ağ** için izin ver, yoksa TV bağlanamaz.

## Test adımları

1. TV'de `/tv` adresini aç, imleç sayfanın üstündeyken **Tamam**'a bas. Üstteki kutu "Ses açık" olmalı, bir "ding" duyulur.
2. Bilgisayardaki panelden numara yazıp **HAZIR**'a bas (Enter da olur).
3. TV'de numara ortaya düşer ve ses çalar. Ne olduğu TV'nin altında ve panelin "TV'den gelen ses raporları" kutusunda yazar.

## Sonucu yorumlama

- **Burada ses geliyor, gerçek sitede gelmiyor:** Sorun sitenin kodunda. Rapor satırlarını geliştiricilere gönder.
- **Burada da ses gelmiyor:** Sorun TV tarayıcısında. Rapordaki hata satırı ("REDDEDİLDİ", "WebAudio" vb.) nedenini gösterir.
