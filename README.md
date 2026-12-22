# YouTube Ko'p Ekran

Bir oynada **8 tagacha (va undan ko'p) YouTube oynasi** — har bir oyna alohida profil, alohida Google akkaunt bilan.

## Nima qiladi

- Bitta havola = bitta oyna. Bir xil havolani 2 marta qo'shsangiz ham 2 ta alohida oyna bo'ladi.
- Har bir slot o'zining shaxsiy WebView2 profilida ishlaydi (`profiles/shared/EBWebView/WV2Profile_slot-N`) — shuning uchun har bir oynada o'z Google akkauntingiz bilan YouTube'ga kirishingiz mumkin. Akkauntlar slot raqamiga biriktiriladi va qayta ochganda ham saqlanadi.
- Havola o'rniga oddiy so'z yozsangiz — o'sha oynada YouTube qidiruv natijalari ochiladi (`youtube.com/results?search_query=...`).
- Slotlar soni cheklanmagan: 10, 20, 30+ oyna qo'shish mumkin.
- Tepadagi launcher panel: havola kiritish, oynalar ro'yxati (`#N` — kattalashtirish, `✕` — o'chirish), sahifalar (`◀ 1/4 ▶`), ustunlar soni, doim yuqorida, to'liq ekran.
- `slot-1` ga qo'shilgan akkaunt `slot-2` dan mustaqil — onangiz, jiyanlaringiz, o'zingiz uchun alohida akkauntlar.
- **Akkauntlar esdan chiqmaydi:** har bir slotning Google akkaunti `profiles/shared/EBWebView/WV2Profile_slot-N` da doimiy saqlanadi (ilova o'chib qayta ochilsa ham). Launcher'da slot yonida ulangan akkaunt nomi/emaili yashil nuqta bilan ko'rinib turadi va `slots.json` dagi `accounts` bo'limiga ham yoziladi. Oynani `✕` bilan o'chirsangiz ham profil o'chmaydi — shu slotga yangi havola qo'shsangiz avvalgi akkaunt bilan davom etadi.

## Optimizatsiya (ko'p oyna uchun)

- **Umumiy WebView2 muhiti:** barcha oynalar bitta browser/GPU/network processdan foydalanadi; har bir slot esa alohida profil nomiga ega (`profiles/shared/EBWebView/WV2Profile_slot-N`) — shuning uchun har bir oynada alohida Google akkaunt saqlanadi. O'lchov: **20 oyna 240p da ~1.7 GB RAM va 26 process** (avval alohida muhitlarda 12 GB va 157 process edi).
- **Yashirin oynalarda xotira "Low":** boshqa sahifadagi yoki fokusda yashirilgan oynalar `MemoryUsageTargetLevel = Low` rejimga o'tadi (xotirasi siqiladi), lekin ishlab turaveradi; ko'rsatilganda yana `Normal` bo'ladi.
- **Oynalar yopilmaydi:** har bir oyna ochilgach ilova yopilguncha ishlab turadi — sahifa almashtirilganda faqat ko'rinmas (yashirin) bo'ladi, xotira bo'shatish uchun yopilmaydi. 30 ta oyna ham bir vaqtda ishlay oladi.
- **Sahifalash:** ekranda qulay bo'lishi uchun har sahifada 8 ta oyna ko'rinadi (`◀ 1/4 ▶`). Boshqa sahifadagi oynalar birinchi marta o'sha sahifa ochilganda yaratiladi, keyin doim ishlab turaveradi (qayta yuklanmaydi).
- **Fokusda avtomatik pauza:** biror oynani kattalashtirsangiz (`#N`), boshqa barcha oynalardagi videolar `video.pause()` orqali to'xtatiladi va yashiriladi. Kichraytirganda avval ijro etilayotgan videolar o'zi davom etadi.
- **Sifat cheklovi:** kichik oynalardagi videolar sozlamada tanlangan sifatda (standart **240p**) ijro etiladi — strim va oddiy videolar uchun bir xil. Sifat launcher panelidagi "Sifat" tanlagichidan o'zgartiriladi (144p–1080p). Har 20 sekundda qayta qo'llanadi (reklama/yangi videodan keyin ham). Kattalashtirilgan oynada sifat maksimal (`hd1080`) bo'ladi.
- **GPU va disk:** video dekodlash/chizish videokartaga yuklanadi (`--enable-gpu-rasterization`, `--enable-zero-copy`, `--ignore-gpu-blocklist`), kesh esa SSD/diskka yoziladi (`--disk-cache-size=512MB`) — RAM va CPU kamroq band bo'ladi.
- **Qora tema:** YouTube va launcher `Theme::Dark` rejimida ochiladi (`prefers-color-scheme: dark`), yuklanish paytida oq flash yo'q (fon qora).
- **Launcher:** havola kiritish, sahifalar, slot chiplari (akkaunt nomi/email + sarlavha tooltip), sifat, ustunlar, ⟳ yangilash, ⏸/▶ pauza-davom, 📌 doim yuqorida, ⛶ to'liq ekran.

## Server kerakmi?

**Yo'q — server kerak emas.** `YT-Kop-Ekran.exe` to'liq lokal desktop ilova:

- Ma'lumotlar (slots.json, profillar, akkauntlar, kesh) faqat kompyuterda saqlanadi
- Faqat internet kerak — YouTube sahifalarini ochish uchun
- Hech qanday backend, baza yoki hosting talab qilinmaydi
- Internet bo'lmasa ham ilova ochiladi va sozlamalar/akkauntlar joyida turadi (videolar yuklanmaydi)

## Ishga tushirish

`YT-Kop-Ekran.exe` ni ikki marta bosing.

- `YT-Kop-Ekran.exe --all` — barcha sahifalardagi oynalarni darhol ochadi (o'lchov/sinov uchun; 20 oyna 240p da ~12 GB RAM oladi).

- Birinchi marta: Node/Rust kerak emas — exe tayyor.
- Sozlamalar exe yonidagi `slots.json` da, profillar `profiles/` papkasida saqlanadi.
- `launcher.html` va `multi-youtube.html` exe yonida bo'lsa, exe ularni diskdan o'qiydi (tahrirlash mumkin). Bo'lmasa — exe ichidagi nusxa ishlatiladi.

## Zaxira variant (brauzer)

`BOSHLASH.cmd` — xuddi shu g'oyaning oddiy brauzer versiyasi (bitta sahifada iframe orqali ko'p video; alohida Google akkauntlar yo'q).

`SERVERNI-TOXTATISH.cmd` — lokal serverni to'xtatadi.

## Rust loyihasini qurish

```powershell
cd rust-app
cargo build --release
```

Talab: Rust (stable) + MSVC Build Tools + WebView2 Runtime (Windows 10/11 da o'rnatilgan bo'ladi).

## Loyiha tuzilishi

```
multi-youtube/
├── YT-Kop-Ekran.exe        # tayyor ilova
├── launcher.html           # yuqori panel (launcher) interfeysi
├── multi-youtube.html      # brauzer zaxira versiyasi (iframe grid)
├── BOSHLASH.cmd            # brauzer versiyasini ochish
├── SERVERNI-TOXTATISH.cmd  # lokal serverni to'xtatish
├── rust-app/
│   ├── Cargo.toml
│   └── src/main.rs         # Rust ilova (tao + wry WebView2)
└── README.md
```
