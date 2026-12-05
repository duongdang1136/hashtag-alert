# Cài đặt Hashtag Alert

## Cấu hình

Dùng token Telegram hiện tại khi thay thế dịch vụ. Chỉ chạy một tiến trình polling cho cùng token. Điền URL và key của dự án Supabase đang lưu dữ liệu Hashtag Alert.

| Biến môi trường | Giá trị mặc định |
| --- | --- |
| `TELEGRAM_BOT_TOKEN` | Bắt buộc |
| `SUPABASE_URL` | Bắt buộc |
| `SUPABASE_KEY` | Bắt buộc |
| `MONITOR_INTERVAL_MINUTES` | 10 phút |
| `MAX_POSTS_PER_CHECK` | 5 video mỗi tài khoản |
| `ALERT_ONLY_RECENT_POSTS` | `true`, chỉ cảnh báo video trong hai chu kỳ gần nhất |
| `TIKTOK_REQUEST_DELAY` | 2 giây giữa các lượt kiểm tra tài khoản |
| `TIKTOK_MAX_RETRIES` | 3 lần thử lại khi lỗi kết nối hoặc HTTP 5xx |
| `LOG_LEVEL` | `INFO` |

## Supabase

- Dự án đã có các bảng Hashtag Alert và đã chạy migration đa người dùng thì dùng lại cấu hình hiện tại.
- Với schema cũ chưa có `creator_subscriptions` hoặc `hashtag_cluster_alerts`, chạy [migration 001](../migrations/001_multi_user_hashtag_intelligence.sql) trong Supabase SQL Editor. Kiểm tra quyền truy cập theo cấu hình hiện có.
- Với dự án Supabase mới, chạy [schema](../src/database/schema.sql) trong SQL Editor.

## Chạy dịch vụ bằng Docker Compose

GitHub Actions build và publish image Linux amd64 lên GHCR khi có commit trên `master`. Tag của image là SHA đầy đủ của commit. VPS đọc cấu hình bot từ `/etc/pulselab/tiktok-alert.env`. Với gói private, đăng nhập GHCR trên VPS bằng token có quyền `read:packages` trước khi pull.

```sh
export HASHTAG_ALERT_IMAGE='ghcr.io/duongdang1136/hashtag-alert:<commit-sha>'
docker compose -p hashtag-alert -f compose.production.yaml pull tiktok-alert
docker compose -p hashtag-alert -f compose.production.yaml up -d --no-build tiktok-alert
docker compose -p hashtag-alert -f compose.production.yaml logs -f tiktok-alert
```

## Kiểm tra local

Từ thư mục Hashtag Alert, chạy `cargo test --locked`. Bộ test dùng fixture và giả lập Telegram/Supabase qua HTTP. Để thử scraper với các hồ sơ TikTok công khai, chạy riêng:

```sh
cargo test --locked --test tiktok -- --ignored
```
