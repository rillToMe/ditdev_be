# ditdev_be_rust

Backend API untuk portofolio pribadi - ditulis ulang dari Node.js/Express ke **Rust**. Single binary, performa tinggi, dan type-safe.

## Fitur

- **Autentikasi** - JWT (login, verify, logout, daftar sesi aktif), bcrypt cost 12
- **Projects & Certificates** - CRUD lengkap dengan upload file ke Cloudflare R2
- **Journey & Career Quest** - pendidikan dan pekerjaan dikelola melalui admin, dengan kategori, urutan, status, skills, ikon, dan warna
- **Stats** - statistik portofolio dengan auto-calc (months-diff, total projects)
- **Upload** - image (5 MB) dan PDF (10 MB) ke Cloudflare R2
- **Chat AI** - proxy ke Cerebras LLM dengan RAG context + rate limit per-IP
- **Contact form** - diteruskan ke Discord webhook
- **XP system** - XP harian deterministik (seeded PRNG) + bonus XP per visitor
- **GitHub activity** - proxy ke GitHub API dengan cache server-side
- **Health check** - liveness + status database & R2

## Tech Stack

| Concern | Teknologi |
|---|---|
| Web framework | [axum](https://github.com/tokio-rs/axum) |
| Runtime | tokio |
| Database | PostgreSQL via [sqlx](https://github.com/launchbadge/sqlx) (migration bawaan) |
| Object storage | Cloudflare R2 (`aws-sdk-s3`) |
| Auth | `jsonwebtoken`, `bcrypt` |
| HTTP client | `reqwest` |
| Middleware | `tower-http` (CORS, tracing) |
| Logging | `tracing` |

## Persyaratan

- Rust **stable ≥ 1.85** (edition 2024)
- PostgreSQL - bisa Neon (serverless) atau lokal

## Setup

```bash
# 1. Salin file environment lalu isi
cp .env.example .env

# 2. Jalankan
cargo run
```

Server akan berjalan di `http://localhost:2817`. Migrasi database **dijalankan otomatis** saat startup.

## Konfigurasi (Environment Variables)

| Variable | Wajib | Default | Keterangan |
|---|---|---|---|
| `PORT` | - | `2817` | Port server |
| `APP_ENV` | - | `development` | `production` menyembunyikan detail error |
| `LOG_LEVEL` | - | `info` | Level log |
| `DATABASE_URL` | ✅ | - | Connection string PostgreSQL |
| `DB_SSL_REJECT_UNAUTHORIZED` | - | `true` | Verifikasi TLS (nonaktifkan hanya untuk dev lokal) |
| `JWT_SECRET` | ✅ | - | Secret untuk sign/verify token |
| `JWT_EXPIRE` | - | `24h` | Masa berlaku token |
| `R2_ACCOUNT_ID` | ✅ | - | Cloudflare R2 |
| `R2_ACCESS_KEY_ID` | ✅ | - | Cloudflare R2 |
| `R2_SECRET_ACCESS_KEY` | ✅ | - | Cloudflare R2 |
| `R2_BUCKET_NAME` | ✅ | - | Nama bucket (`porto-ditdev`) |
| `R2_PUBLIC_URL` | ✅ | - | URL publik file (mis. `https://cdn.example.com`) |
| `XKIRO_API_KEY` | - | - | API key Xkiro (dipakai chat AI) |
| `XKIRO_MODEL` | - | `deepseek/deepseek-v4-flash` | Model Xkiro yang dipakai chat |
| `CEREBRAS_API_KEY` | - | - | API key Cerebras (tidak dipakai lagi, cadangan) |
| `CEREBRAS_MODEL` | - | `gpt-5.5` | Model Cerebras (tidak dipakai lagi, cadangan) |
| `RAG_SERVICE_URL` | - | `http://localhost:8765` | Service RAG eksternal |
| `DISCORD_WEBHOOK_URL` | - | - | Webhook Discord (untuk contact form) |
| `GITHUB_USERNAME` | - | `rillToMe` | Username GitHub |
| `GITHUB_TOKEN` | - | - | Token GitHub (opsional, naikkan rate limit ke 5000/jam) |
| `CLIENT_URL` / `ADMIN_URL` | - | - | Whitelist CORS tambahan |

## API Endpoints

Semua respons mengikuti format `{ "success": boolean, "message"?: string, "data"?: ... }`.

### Auth - `/api/auth`
| Method | Path | Auth | Keterangan |
|---|---|---|---|
| POST | `/api/auth/login` | - | Login, dapatkan token |
| GET | `/api/auth/verify` | JWT | Verifikasi token |
| POST | `/api/auth/logout` | JWT | Logout (token di-blacklist) |
| GET | `/api/auth/sessions` | JWT | Daftar sesi aktif |

### Content - `/api/projects`, `/api/certificates`
CRUD standar: `GET /` (publik), `GET /{id}` (publik), `POST /`, `PUT /{id}`, `DELETE /{id}` (JWT).

### Stats - `/api/stats`
`GET /` dan `GET /{key}` publik; `POST /`, `PUT /{key}`, `DELETE /{key}` butuh JWT. Nilai `total_projects` dan statistik berbasis `start_date` dihitung otomatis.

### Journey & Career Quest - `/api/journey`

`GET /` publik; filter opsional `?category=education` atau `?category=work`. Hasil diurutkan berdasarkan `sort_order` terkecil, lalu ID terbaru. `POST /`, `PUT /{id}`, dan `DELETE /{id}` memerlukan JWT admin. Kategori entri tidak berubah saat edit.

Field wajib: `category`, `title`, `institution`, `period`, `status` (`ongoing` / `completed`), `color` (`#RRGGBB`), dan `icon` (`flag`, `crown`, `star`, atau `scroll`). Field opsional: `location`, `description`, `employment_type`, `tags`, dan `sort_order` (default `0`). Maksimal 20 skills, masing-masing 64 karakter.

Migrasi `004_timeline_entries.sql` menambahkan dua pendidikan lama dan satu entri PKL SEO / Digital Marketing di PT Punca Media Digitala. Periode PKL: 30 November 2026 sampai target selesai 16 April 2027, dengan status berlangsung. Seed hanya berjalan saat migrasi pertama diterapkan, sehingga data yang dihapus melalui admin tidak muncul lagi saat restart.

Tambah, edit, dan hapus entri mengirim hook indeks RAG di background dengan ID `timeline_<id>`. Rebuild penuh juga membaca pendidikan dan pekerjaan langsung dari `timeline_entries`. Setelah deploy backend dan RAG versi ini, jalankan **Admin → RAG Index → Rebuild index** sekali untuk mengganti data pendidikan JSON lama. Jika hook gagal, perubahan tetap tersimpan di database; gunakan rebuild untuk menyinkronkan ulang.

Backend dan RAG harus memakai database yang sama serta nilai `RAG_API_SECRET` dan `RAG_REBUILD_SECRET` yang cocok. Kredensial rebuild dikirim terpisah: header `X-RAG-Secret` untuk akses API dan body `secret` untuk izin rebuild penuh.

Deploy backend beserta migrasinya sebelum frontend. Migrasi disertakan dalam binary; build ulang backend untuk menyertakan migrasi baru.

### Upload - `/api/upload`
| Method | Path | Keterangan |
|---|---|---|
| POST | `/api/upload` | Upload image (≤ 5 MB, jpeg/jpg/png/gif/webp) ke R2 |
| POST | `/api/upload/pdf` | Upload PDF (≤ 10 MB) ke R2 |
| DELETE | `/api/upload/{filename}` | Hapus file dari R2 |

Semua butuh JWT. Body multipart.

### Chat AI - `/api/chat`
| Method | Path | Keterangan |
|---|---|---|
| POST | `/api/chat` | Kirim pesan ke CHANGLI-AI (Cerebras + RAG context). Rate limit 50/jam per IP |

### Contact - `/api/contact`
| Method | Path | Keterangan |
|---|---|---|
| POST | `/api/contact` | Kirim pesan → Discord webhook |

### GitHub - `/api/github`
| Method | Path | Keterangan |
|---|---|---|
| GET | `/api/github/activity` | Data aktivitas GitHub (events, user, repos), cache 15 menit |
| GET | `/api/github/heatmap` | Gambar contribution heatmap, `Cache-Control: max-age=3600` |

### XP - `/api/xp`
| Method | Path | Keterangan |
|---|---|---|
| GET | `/api/xp` | Total XP (base + bonus) |
| POST | `/api/xp/tick` | Tambah bonus XP (1–4), cooldown 2 detik per IP |

### Health - `/api/health`
`GET /`, `GET /detailed`, `GET /ping`, `GET /database` - semuanya publik.

## Testing

```bash
cargo test
```

Mencakup unit test untuk logika inti: kalkulasi XP (diverifikasi terhadap referensi Node), months-diff, sanitasi nama file, parser durasi JWT, rate limiter, dan validasi email.

## Deployment

```bash
cargo build --release
```

Hasilnya satu binary statis (`target/release/ditdev_be_rust.exe`). Cukup jalankan binary + mount `.env`, tanpa perlu runtime lain. Disarankan di belakang reverse proxy (nginx/Caddy/Cloudflare) untuk HTTPS.

## Struktur Project

```
ditdev_be_rust/
├── migrations/          # sqlx migrations (001_init, 002_fix_schema)
├── src/
│   ├── main.rs          # bootstrap: config → db → router → serve
│   ├── config.rs        # konfigurasi dari environment
│   ├── error.rs         # error handling → JSON response
│   ├── state.rs         # shared state (Arc<AppState>)
│   ├── util.rs          # helper (parse date, PgTimestamp, months-diff)
│   ├── controllers/     # handler per domain
│   ├── middleware/      # auth (JWT) + rate limiting
│   ├── routes/          # definisi route per domain
│   └── services/        # db, r2, rag, cerebras, discord, github, xp
├── .env.example
└── Cargo.toml
```
