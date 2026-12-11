/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use preferences::{Preferences, Value};
use reversi_engine::Player;

use crate::Game;

const BOARD: &str = "board";
const TURN: &str = "turn";

/// Persists the game in the shared preferences, only writing when it changed.
pub(crate) struct GameSaver {
    prefs: Preferences,
    dirty: bool,
}

impl GameSaver {
    pub(crate) fn new() -> Self {
        Self {
            prefs: Preferences::new("nl.bplaat.Reversi").expect("Failed to open preferences"),
            dirty: false,
        }
    }

    /// Load the saved game, or start a new one when there is none.
    pub(crate) fn load(&self) -> Game {
        let board = match self.prefs.get(BOARD) {
            Ok(Some(Value::String(board))) => board.parse().ok(),
            _ => None,
        };
        let turn = match self.prefs.get(TURN) {
            Ok(Some(Value::String(turn))) => match turn.as_str() {
                "black" => Some(Player::Black),
                "white" => Some(Player::White),
                _ => None,
            },
            _ => None,
        };
        let (Some(board), Some(turn)) = (board, turn) else {
            return Game::default();
        };
        let mut game = Game {
            board,
            turn,
            ..Game::default()
        };
        // Restores the game over state, saved games already passed when needed
        game.advance_passes();
        game
    }

    /// Mark the game changed, to be written at the next save.
    pub(crate) const fn changed(&mut self) {
        self.dirty = true;
    }

    /// Write the game when it changed since the last save.
    pub(crate) fn save(&mut self, game: &Game) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let turn = match game.turn {
            Player::Black => "black",
            Player::White => "white",
        };
        if let Err(error) = self
            .prefs
            .set(BOARD, game.board.to_string())
            .and_then(|()| self.prefs.set(TURN, turn))
        {
            eprintln!("Failed to save game: {error}");
        }
    }
}
