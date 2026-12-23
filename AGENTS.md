# Instructions for AI agents

Read [docs/ENGINE.md](docs/ENGINE.md) first: ideas, crates, one tick, and the rules for engine code. To work *in a
game*, open the game's own folder and its `CLAUDE.md`; games are in `games/` and `samples/`.

- Do not open windows while the user is at the computer, unless they ask. Tests, `mote shot` and `mote do` need none.
- `cargo test -p mote-ui` tests one crate. `scripts/ci/tests.sh all` is everything: about 15 minutes, most of it
  real releases.
- After a change to `crates/mote-core/src/nodes.rs`, renew the C# classes with
  `cargo run -p mote-script --example generate_csharp`. After a change to a command, renew its page with
  `MOTE_UPDATE_DOCS=1 cargo test -p mote-agent --test docs`.
- Nothing about one particular game goes into `crates/` or `csharp/`.
- Fonts, pictures, sound and code by others need a licence that allows selling games with them, and an entry in
  [THIRD_PARTY.md](THIRD_PARTY.md). Never commit asset packs, or models with moves from
  one: users get those from their authors.
