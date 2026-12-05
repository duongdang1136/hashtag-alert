# Hashtag Alert

Bot Telegram theo dõi video mới của các tài khoản TikTok công khai, phân tích hashtag và gửi cảnh báo theo danh sách theo dõi của từng người dùng. Bot cũng phát hiện hashtag xuất hiện trên nhiều tài khoản.

## Chạy local

Cần Rust stable, token bot Telegram và thông tin kết nối Supabase. Từ thư mục này, sao chép `.env.example` thành `.env` và điền `TELEGRAM_BOT_TOKEN`, `SUPABASE_URL`, `SUPABASE_KEY`.

```sh
cargo test --locked
cargo run --locked --release
```

Khi nâng cấp, giữ nguyên URL, key và dữ liệu Supabase của dịch vụ hiện tại. Xem [hướng dẫn cài đặt](docs/SETUP_GUIDE.md) để kiểm tra schema và chạy bằng Docker Compose.

## Lệnh Telegram

| Lệnh | Chức năng |
| --- | --- |
| `/start`, `/help` | Mở hướng dẫn |
| `/add <username hoặc link> <tên gợi nhớ>` | Theo dõi tài khoản |
| `/remove <username hoặc link>` | Bỏ theo dõi |
| `/list` | Xem danh sách và trạng thái theo dõi |
| `/hashtags <username> <7 hoặc 30>` | Xem hashtag phổ biến trong 7 hoặc 30 ngày |

## Mã nguồn

- `src/tiktok/` đọc danh sách video, mô tả, thời gian đăng và hashtag từ trang công khai.
- `src/hashtags/` phân tích và thống kê hashtag.
- `src/database/` lưu và truy vấn dữ liệu qua Supabase PostgREST.
- `src/telegram/` nhận lệnh và gửi cảnh báo.
- `src/monitor.rs` kiểm tra tài khoản theo lịch, chống trùng và gửi cảnh báo.
