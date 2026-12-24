# Contributing

Reports of what does not work are the most useful thing: say what you did, what happened, your system, and what
`mote doctor` prints. A replay (`mote replay save`) shows a fault in a game exactly.

For a change, open an issue first when it is more than a repair. Then:

1. Read the rules for engine code in [docs/ENGINE.md](docs/ENGINE.md).
2. Add a test that fails without your change.
3. Run the tests of the crates you touched. The pull request runs all of them on Linux, Windows and macOS.

The maintainer reviews every pull request; nothing merges on its own. If it is your first one, the maintainer also has
to approve the automatic checks before they run. Please ask before you change `.github/workflows` or add a dependency.
Commits need a no-reply email address, because everything here is public: GitHub gives you one under Settings, Emails.

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md). Weaknesses go to [SECURITY.md](SECURITY.md), not into an issue.

Changes written with an AI are welcome when you have read and tried them yourself.

Unless you say otherwise, what you contribute is under the licence of this project, MIT OR Apache-2.0, without further terms.
