# Neon Hold'em

Game Texas Hold'em chơi đơn với AI, viết bằng Rust và [macroquad](https://github.com/not-fl3/macroquad). Nền xoáy pixel, vạch quét CRT; bài và chip có hiệu ứng chia, lật, bay. Toàn bộ âm thanh và nhạc nền được tổng hợp bằng code, không dùng file âm thanh.

![Neon Hold'em](docs/screenshot.png)

## Chạy game

Cần Rust (cài bằng [rustup](https://rustup.rs) hoặc `brew install rust`).

```sh
cargo run --release
```

Ở menu, chọn độ khó và số đối thủ (1–3), rồi bấm **DEAL ME IN**.

## Luật chơi

- Texas Hold'em không giới hạn mức cược. Mỗi người có $1000, blind 10/20, nút dealer xoay vòng mỗi ván.
- Có đủ 4 vòng cược (preflop, flop, turn, river) rồi so bài. Game tự chia pot phụ khi có người all-in.
- Bạn hết tiền là thua. Bạn thắng khi tất cả AI hết tiền.

## Điều khiển

| Hành động | Chuột | Phím |
|---|---|---|
| Bỏ bài | FOLD | `F` |
| Theo / không cược | CHECK / CALL | `C` |
| Tăng cược | RAISE (chỉnh mức bằng `−` `+` hoặc lăn chuột) | `R` |
| Cược hết tiền | ALL IN | |
| Ván tiếp theo | NEXT HAND | `Enter` |
| Bật/tắt âm thanh | | `M` |

## Độ khó AI

AI chia bài ngẫu nhiên nhiều lần (mô phỏng Monte Carlo) để ước lượng khả năng thắng, rồi so với tỷ lệ giữa số tiền phải theo và pot.

| Mức | Cách chơi |
|---|---|
| EASY | Mô phỏng ít, ước lượng sai nhiều, hay theo cược, đôi khi tăng cược bừa |
| MEDIUM | Mô phỏng vừa, tăng cược khi bài mạnh, bỏ bài khi không đáng theo |
| HARD | Mô phỏng nhiều nhất, cược theo độ mạnh của bài, thỉnh thoảng bluff |

## Cấu trúc code

- [`src/poker.rs`](src/poker.rs): luật chơi, đánh giá bài, chia pot, AI và test. Không có code vẽ.
- [`src/main.rs`](src/main.rs): giao diện, hiệu ứng, shader nền.
- [`src/sfx.rs`](src/sfx.rs): tổng hợp hiệu ứng âm thanh và vòng nhạc nền.

Chạy test:

```sh
cargo test --release
```

Tự chụp màn hình (để kiểm tra giao diện): chạy `NEON_SHOT=out.png cargo run --release`. Game sẽ tự vào bàn, chụp sau 6 giây rồi thoát; dùng `NEON_SHOT_T` để chọn số giây khác.

## Giới hạn

- Blind không tăng dần, chưa chơi mạng.
- All-in với số tiền nhỏ hơn mức tăng cược tối thiểu vẫn mở lại quyền tăng cược cho người khác (luật thật thì không).
