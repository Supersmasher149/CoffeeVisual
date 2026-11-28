# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

CoffeeVisual is a Rust application built on the Bevy game engine (pinned to 0.18.1, edition 2024). It is currently a minimal scaffold: a single `src/main.rs` that opens a window and spins a cube.

Bevy is held at 0.18.x because the installed Rust toolchain is 1.93.1 and Bevy 0.20 requires Rust 1.97+. Upgrade the toolchain before bumping Bevy. Bevy's API changes between minor versions, so check the docs for the pinned version rather than relying on memory.

## Commands

- Run: `cargo run`
- Type-check (faster than a build): `cargo check`
- Lint: `cargo clippy`
- Format: `cargo fmt`
- Tests: `cargo test`, or a single test with `cargo test <name>`. There are no tests yet.

The first build compiles all of Bevy and takes several minutes. `Cargo.toml` sets `opt-level = 3` for dependencies and `opt-level = 1` for this crate in the dev profile, so later rebuilds stay fast and the app runs at a usable frame rate without `--release`.

## Architecture

The app follows Bevy's ECS pattern. `main` builds an `App` with `DefaultPlugins`, registers `Startup` systems (scene setup) and `Update` systems (per-frame logic), and calls `.run()`. Add new behavior as systems, components and plugins registered on that `App`. As the project grows, prefer splitting features into `Plugin`s over growing `main`.
