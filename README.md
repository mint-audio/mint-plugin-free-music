# Free music for Mint

A plugin for Mint, the music server you run yourself. It brings music whose makers let everybody copy it: indie bands and songwriters, beats, quiet piano, jazz and folk, and whole symphonies. It needs no account and no key.

You get seven shelves on Home, picked by hand, and songs, albums and artists in Mint's search. Every song shows its licence, whom to name, and a link to its page at the source.

## Add it

Mint knows this plugin from the start. If yours doesn't have it:

```sh
mint source add https://mint-audio.github.io/mint-plugin-free-music/
mint plugins install free-music
```

Mint shows the key of the source before you agree. It must be

```
6bab 7a2e 85b1 e25f 66f4 cae5 d1d9 6c18
```

It runs on Linux, on PCs (x86_64) and on ARM computers such as a Raspberry Pi with a 64-bit system (aarch64). Volunteers who help a Mint can also run it on Windows and macOS.

## Where the music comes from

| Source | What is taken from it |
| --- | --- |
| [Internet Archive](https://archive.org) | its copy of the albums on Jamendo, 27 netlabels that gave their own music away, and the classical recordings of Musopen |
| [Open Audio](https://open.audio) | its copy of the Free Music Archive |

Both have a public interface that needs no key, allow programs like this one, and say for every item under which licence it is. The plugin says who it is, asks a few things at a time, and remembers the answers for some hours and covers for longer. The audio goes from the source to your server without detours. If one source is down, the other goes on.

With every song the plugin says what its file is like, as far as the source tells: the format, the size and the average bitrate. So Mint can choose when other plugins have the same song. Neither source names the international number of a recording (ISRC).

Others were left out for a reason:

- **ccMixter** asks programs to stay away from its interface, and its files refuse them.
- **Jamendo** and the **Free Music Archive** give their interface only to programs with a key, or to nobody. Their music comes through the copies above.
- **Musopen** has no public interface. Its recordings come from the Internet Archive.
- **Openverse** only points to other sites, and allows very few searches without an account.
- **Wikimedia Commons** has mostly sound samples and single recordings, without albums and covers.

## Licences

A song is only here if the source names one of these licences for it, in a field made for that:

- public domain and [CC0](https://creativecommons.org/publicdomain/zero/1.0/)
- [CC BY](https://creativecommons.org/licenses/by/4.0/) and [CC BY-SA](https://creativecommons.org/licenses/by-sa/4.0/)
- [CC BY-NC](https://creativecommons.org/licenses/by-nc/4.0/) and [CC BY-NC-SA](https://creativecommons.org/licenses/by-nc-sa/4.0/), but not on a server that sells memberships

Everything else stays out: "no derivatives" licences, because Mint may convert a song to another format; the old sampling licences; and whatever has no licence or one that the plugin doesn't know. Anybody can upload to both sources and claim anything, so two more rules apply. From the Internet Archive only the collections listed in [`src/archive.rs`](src/archive.rs) count, and a file that names another licence than its album stays out. From Open Audio a song counts only if the audio file itself names the licence too.

**If you share a song, play it in public or use it in a video, read its licence.** Most ask you to name the artist.

### A licence is wrong, or your music shouldn't be here

Open an issue in this repository with the link that Mint shows for the song. It then goes onto the list `TAKEN_OUT` in [`src/licence.rs`](src/licence.rs), and the next version of the plugin leaves it out. Please also tell the source, because the file is there and not here. Songs that somebody has already added to their own Mint stay there.

## Build it

With [Rust](https://rustup.rs):

```sh
cargo test                                           # needs no internet
cargo test --test live -- --ignored --nocapture      # asks the real sources a few things
cargo build --release
```

To try it without Mint:

```sh
MINT_PLUGIN_PORT=8099 MINT_PLUGIN_TOKEN=secret cargo run &
curl -H 'Authorization: Bearer secret' -H 'x-mint-plugin-protocol: 2' \
  'http://127.0.0.1:8099/v2/catalog/song/find/search=blue%20moon.json'
```

[`build.sh`](build.sh) makes the programs for all kinds of computers and fills [`docs/`](docs), which is the source that Mint reads: a signed list and the packages. Raise the version in `Cargo.toml` and `plugin.json` first.

## Write your own

A plugin is a program that listens on `127.0.0.1` and answers a handful of addresses with JSON. Take this one as a start:

| | |
| --- | --- |
| [`plugin.json`](plugin.json) | what people see before they install it |
| [`src/server.rs`](src/server.rs) | the door: only Mint gets in, with the token that its launcher gave to both |
| [`src/catalog.rs`](src/catalog.rs) | shelves, search and pages, put together from all sources |
| [`src/entry.rs`](src/entry.rs) | what Mint wants to know about a song, album or artist |
| [`src/archive.rs`](src/archive.rs), [`src/openaudio.rs`](src/openaudio.rs) | one source each. Yours would go here |
| [`src/covers.rs`](src/covers.rs) | keeps covers, and tries again when a source is slow |
| [`src/shelves.rs`](src/shelves.rs) | the albums picked for Home |

Change `id`, `name` and `maker` in `plugin.json`, and the same `id` in `src/server.rs` and `src/catalog.rs`. Then make your own source and put the folder on any web server:

```sh
mint source build my-source --plugin . --name "My plugins"
```

Offer only music that you may offer.

## Licence of the plugin

[MIT](LICENSE). The music has its own licences, see above.
