# Works by others

## In this repository

| Work | Where | Licence |
|---|---|---|
| Inter 4.0, a part of its characters, by the Inter Project Authors | `crates/mote-text/fonts` | [SIL Open Font License 1.1](crates/mote-text/fonts/Inter-LICENSE.txt) |
| JetBrains Mono 2.304, a part of its characters, by the JetBrains Mono Project Authors | `crates/mote-text/fonts` | [SIL Open Font License 1.1](crates/mote-text/fonts/JetBrainsMono-LICENSE.txt) |
| Mote Symbols: a part of DejaVu Sans 2.37, renamed as its licence asks | `crates/mote-text/fonts` | [Bitstream Vera and Arev](crates/mote-text/fonts/MoteSymbols-LICENSE.txt) |
| Caladea, by Huerta Tipográfica | `games/harbour`, `samples/herbarium` | [SIL Open Font License 1.1](games/harbour/fonts/LICENSE-Caladea.txt) |
| Bodies of people: base mesh, shapes, skeleton and weights by the [MakeHuman community](https://static.makehumancommunity.org/) | `crates/mote-kit/data/people.bin` | CC0 1.0 |
| Shapes of faces by Mika Suominen, from the community's asset packs | the same file | CC0 1.0 |

Both were taken as collected in [Anny](https://pypi.org/project/anny/) 0.6.2 by Naver, whose program is not used here.
The curve for bright light in `crates/mote-render/src/shaders/post.wgsl` is Krzysztof Narkowicz's fit of ACES.
The film stocks of `Camera3D.lens`, their curve, the halation and the bend of the glass (`crates/mote-render/src/lens.rs` and
`shaders/lens.wgsl`) follow [RSMPS](https://github.com/GustafMos/rsmps), MIT, Copyright (c) 2026 RSMPS contributors.
Pictures, models and sound of the games and tests are made by programs in this repository.

## Optional, not in this repository

The [Universal Animation Library](https://quaternius.itch.io/universal-animation-library) and the
[Universal Animation Library 2](https://quaternius.itch.io/universal-animation-library-2) by
[Quaternius](https://quaternius.com), CC0 1.0. Users get them from the author.

The [Steamworks SDK](https://partner.steamgames.com) by Valve, all rights reserved, for games on Steam. Developers get it
from Valve, whose agreement lets them pass on its library with their game only. This repository has
no file of it. The names of its functions and the layout of its messages come from the public documentation and from
[steamworks-rs](https://github.com/Noxime/steamworks-rs) (MIT or Apache-2.0), whose code is not used. Mote is not
made or endorsed by Valve.

[whisper.cpp](https://github.com/ggml-org/whisper.cpp) by the ggml authors (MIT) with the
[Whisper](https://github.com/openai/whisper) models by OpenAI (MIT) writes down what was said in a recorded test. It is a program of its
own on the developer's computer; `mote transcribe --get` fetches it from its authors.

## Methods, written anew here

- [WaveFunctionCollapse](https://github.com/mxgmn/WaveFunctionCollapse) by Maxim Gumin (2016): the idea behind
  `crates/mote-collapse`. None of its code or pictures are used.

- Cutting files where their content says so (`crates/mote-update`): the idea comes from
  [LBFS](https://pdos.csail.mit.edu/papers/lbfs:sosp01/lbfs.pdf) by Muthitacharoen, Chen and Mazières (2001), the sum with a
  shift and a table from Gear in Ddelta by Xia and others (2014). Looking for moved pieces with a sum that rolls
  along is the way of [rsync](https://rsync.samba.org) by Tridgell and Mackerras (1996). None of their code is used.

## Libraries

Cargo fetches these when the engine is built; they are not in this repository.

- **In games:** [crates/mote-player/licenses.txt](crates/mote-player/licenses.txt) has every library and font that a game
  made with the engine can contain, with licences and sources. Each release gets it as `licenses.txt`, together with
  the notices of .NET and of the packs it uses. Leave the file with your game. `scripts/licenses.py` renews it.
- **In releases for developers** (`mote export --dev`): also the C# compiler, `Microsoft.CodeAnalysis` (MIT), from NuGet.
- **Only in the tools:** `cargo metadata` lists the rest with their licences. All are free to use in commercial work.

[iroh](https://github.com/n0-computer/iroh) by n0 (MIT or Apache-2.0) connects players over the internet. Its public relays are used
only by games that ask for `internet: true`, and only until they name their own ([docs/MULTIPLAYER.md](docs/MULTIPLAYER.md)).

[kodecs-opus](https://crates.io/crates/kodecs-opus) (BSD-3-Clause) packs voices for the voice chat. It is a port of
[libopus](https://opus-codec.org) by Xiph.Org, Skype, Octasic and others to Rust. The patents on Opus are
[licensed free of charge](https://opus-codec.org/license/) to everybody, also for commercial use.

`symphonia` (MPL-2.0) is used unchanged; who changes its files has to publish those files.
