# Small updates

When a text, a picture or a script changes, players should download that, and not the game again. With Mote this
needs no setup: `mote export` lays releases out for it. This page has what it does, how to see the size of an update before
it goes out, and how a game that is not in a shop updates itself.

```text
mote compare old/ new/                          how large the update is, and which files cause it
mote publish dist/windows updates/windows       add a release to a folder for any web host
mote update https://example.com/windows Game/   what an installed copy does with it
```

An export into a folder with an earlier release compares the two by itself and says so in its first note (up to 4 GB).

## In shops

[SteamPipe](https://partner.steamgames.com/doc/sdk/uploading) cuts files into pieces of about 1 MB, looks for the pieces
of the build before in the new one, and sends the rest, compressed. That holds for players, and for the developer's upload.
So upload the folder as `mote export` made it, one depot for each system, and never an archive of it. Valve names what
spoils this, and a release avoids it:

- **The same input gives the same bytes.** Files stand in an order that follows from their names. No times, no
  paths of the computer, no numbers of the build.
- **What changes often stands together.** Scenes, pages, styles, settings and other texts below 1 MB lie at the end of `game.pack`,
  beside the list of files, which changes with them. A changed word costs a piece or two, however large the game is.
- **What grows does not push the rest.** After every 16 MB or a little more the rest of a piece stays empty, so files behind it keep
  their places. The list of files has sizes, not places.
- **Large games have several packs.** Above 256 MB, large folders get a pack of their own (`game-<folder>.pack`), because
  Steam writes a whole file anew on the player's disk when something in it changes. They are read piece by piece while the
  game runs, not loaded into memory.
- **Nothing is compressed or encrypted.** Shops compress by themselves. A pack that is compressed as a whole
  looks new after every change.

Two things cannot be split. All scripts are compiled into one file, which costs a few MB after each change. A new version
of the engine changes the program. A picture or model that is exported from its source again may differ in every byte
although it looks the same; `mote compare` shows such files.

`mote compare` works like SteamPipe as far as Valve describes it, and does not ask Steam. Valve does not say
whether pieces are found when they have moved by a few bytes. If the answer matters, there is a second line with the size for
a shop that does not find them. The partner site shows the true size of an update after the upload, before it goes live.

## Without a shop

`mote publish <release> <folder>` adds a release to a folder. Put that folder on any web host that serves files; there is
no program on the server. Keep the folder, and publish the next release into it: only the new files in it have to be
uploaded, `latest.json` last. Files that nobody needs any more are removed; those of the version before stay, for
players who are just fetching it.

An installed copy looks at `latest.json`, compares the new version with what it has, and fetches the rest. It does not matter
which version it has, or whether somebody changed it. Pieces are 16 to 256 KB here and are cut by content, so they are found
wherever they have moved to.

- Every download and every finished file is checked against its fingerprint.
- An interrupted update goes on where it was. Whole downloads are kept; at most four of up to 4 MB begin again.
- The new version is put together beside the old one and takes its place at the end, in one step.

`mote update` does this from the command line. A launcher does it with the crate `mote-update`, which has few
dependencies and knows nothing about the engine:

```rust
use mote_update::{install, newest, Progress, Web};

let web = Web("https://example.com/windows".into()); // uses curl, which Windows, macOS and most Linux systems have
let latest = newest(&web)?;
if latest.version != installed {
    install(&web, &latest, &[&old], &work, &new, &|p| if let Progress::Downloading { done, all } = p { show(done, all) })?;
}
```

`old` is only read and may stay as a way back. Other ways to fetch files implement the trait `Source`, one function. The engine
brings no finished launcher with a window yet.

Whoever can write into the folder on the host decides what players get, so use https and guard that access. The
fingerprints find damage, not a host that was taken over.

An update needs room for a second copy of the game, and reads all of the old one. That suits games up to some GB; larger
ones are better off in a shop.

## On the web

A page has packs of about 8 MB, and each has its fingerprint in its address. Browsers keep what did not change, so a
returning player fetches the packs with changes.

## The folder of updates

```text
latest.json      version, news, size, and the name of the table
<id>.table       deflated JSON: files as [name, size, id, program, recipe, bundle, at, length], bundles as [id, raw, size]
<id>.bundle      deflated pieces of files, up to 4 MB together
```

An `id` is the first 16 bytes of a SHA-256. Every file except `latest.json` is named by its content and never changes, so
a cache may keep it forever. A file that is cut has a recipe, the list of its pieces, in a bundle of its own kind. The way of
cutting is part of the format: changing it would send every game once as a whole.

## The packs

`crates/mote-runtime/src/packs.rs`. Files stand one after the other; at the end of `game.pack` are the list of all packs and
their files with sizes, the length of that list, and `MOTEPK02`.
