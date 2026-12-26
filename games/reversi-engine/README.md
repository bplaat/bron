# Reversi Engine

The Othello engine of [Reversi](../reversi), in its own crate so it can be built for speed while the
game is built for size. It is derived from [Hans Wennborg's Othello implementation](https://www.hanshq.net/othello.html)
in C and adapted to safe and `no_std` Rust. The board is stored as one 64-bit bitboard per player.

## Getting started

```rs
use reversi_engine::{Othello, Player};

let mut board = Othello::default();
let movement = board
    .compute_move_cancellable(Player::Black, 6, 100_000, &|| false)
    .expect("black can move at the start");
assert!(board.make_move(Player::Black, movement));
println!("{board}");
```

The search is an iterative negamax that stops at the given depth or number of search nodes, or when
the `cancelled` callback returns `true`. The game runs it on a background worker thread and cancels
it when the board changes.

Boards can also be printed and parsed as text with `Display` and `FromStr`, which is handy for tests.

## Benchmark

```sh
cargo bench -p reversi-engine
```

## License

Copyright © 2017 Hans Wennborg

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../LICENSE) license.
