# YouTube Ko'p Ekran

Bir oynada **8 tagacha (va undan ko'p) YouTube oynasi** — har bir oyna alohida profil, alohida Google akkaunt bilan.

## Nima qiladi

- Bitta havola = bitta oyna. Bir xil havolani 2 marta qo'shsangiz ham 2 ta alohida oyna bo'ladi.
- Har bir slot o'zining shaxsiy WebView2 profilida ishlaydi (`profiles/slot-N`) — shuning uchun har bir oynada o'z Google akkauntingiz bilan YouTube'ga kirishingiz mumkin. Akkauntlar slot raqamiga biriktiriladi va qayta ochganda ham saqlanadi.
- Havola o'rniga oddiy so'z yozsangiz — o'sha oynada YouTube qidiruv natijalari ochiladi (`youtube.com/results?search_query=...`).
- Slotlar soni cheklanmagan: 10, 20, 30+ oyna qo'shish mumkin.
- Tepadagi launcher panel: havola kiritish, oynalar ro'yxati (`#N` — kattalashtirish, `✕` — o'chirish), sahifalar (`◀ 1/4 ▶`), ustunlar soni, doim yuqorida, to'liq ekran.
- `slot-1` ga qo'shilgan akkaunt `slot-2` dan mustaqil — onangiz, jiyanlaringiz, o'zingiz uchun alohida akkauntlar.

## Optimizatsiya (ko'p oyna uchun)

- **Sahifalash:** bir vaqtda ko'pi bilan 8 ta faol WebView ishlaydi (joriy sahifa). Boshqa sahifalardagi oynalar URL sifatida saqlanadi, sahifa ochilganda yaratiladi va eski sahifa oynalari yopilib xotira bo'shatiladi. Shu hisobiga 30 ta oyna ham qotmaydi.
- **Fokusda avtomatik pauza:** biror oynani kattalashtirsangiz (`#N`), boshqa barcha oynalardagi videolar `video.pause()` orqali to'xtatiladi va yashiriladi. Kichraytirganda avval ijro etilayotgan videolar o'zi davom etadi.
- **Sifat cheklovi:** kichik kataklardagi videolar 240p (`small`) da ijro etiladi — CPU/GPU va trafik tejaladi. Kattalashtirilgan oynada sifat maksimal (`hd1080`) bo'ladi.

## Ishga tushirish

`YT-Kop-Ekran.exe` ni ikki marta bosing.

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
