# Nova Kit

Shared Rust crates for the Nova applications, under GPL-3.0-or-later.

| Package | Responsibility |
| --- | --- |
| `nova-sync` | HLC record engine, durable snapshots, authenticated pairing/membership, package transport and optional Nova playback/progress policies |
| `nova-playback-api` | Optional Nova video remote-control models; omitted by Reader |
| `nova-storage` | redb JSON storage, atomic batches, collections, compressed metadata and durable sequences; `fs` (atomic writes, private directories, free space) and the optional `zip` bounded archive reader |
| `addons` | Stremio addon URL builders, protocol types and response parsing, with an optional blocking HTTP client |
| `nova-download` | Existing download jobs, HTTP resume, finite HLS bundles, cancellation, filesystem capacity and offline budgeting |
| `nova-ui-base` | Slint source components, the Cinema theme (palette, design tokens, accent and card/button style presets) and associated assets |
| `nova-cache` | Processed image variants, decoded LRU, atomic encoded-page cache, batched usage index and incremental grouped eviction |
| `nova-image` | Shared bounded AVIF/JPEG XL still codecs and incremental JPEG XL previews, shared by Nova and Reader |
| `nova-net` | Public-address filter, the Android bundled-root TLS configuration, the HTTPS-only redirect policy and capped body reads |
| `nova-backup` | The portable backup ZIP/JSON container: manifest, limits, checksums and strict decoding behind an application `Schema` |
| `nova-update` | The in-app updater: GitHub release checks, the per-device file choice, SHA-256-verified downloads, the Android installer handoff, the Windows portable-zip swap and the AppImage replace, behind an application `Host` |
| `nova-android` | Android JNI glue: the retained Application context, class lookup, headless bootstrap, exception clearing, the download foreground service state machine, persisted periodic jobs, notifications by key, read-only access to the user's files and folders, the pending-request slot, the C++ runtime function 64-bit Skia needs that NDK 26 lacks, and the Java sources rendered for each application |
| `nova-diagnostics` | Tracing setup, the saved rotating log with credential redaction, the Android panic hook, why the app last closed, the cold-start timeline and the connectivity probe, behind an application `Product` |

Download jobs keep their media/episode fields; the download schema is not
generalized.

## Storage

Applications supply their own directory to `init_at`; the filename remains
`nova.redb`. The API owns one process-wide database and must be initialized once.
Sharing the crate does not require applications to share data directories.

## UI components

The source package contains scrolling, icons, touch/slider input, finger-following
horizontal rails (`TouchRail`), focus markers,
search fields, dropdowns, filter chips, menus and generic Settings controls.
Component bodies and behavior are preserved; image paths now point to packaged
assets. Lucide SVG attribution and license notices are retained beside the icons.

Components import the host's `@NovaUiShared` globals. The minimal compatible
contract is provided in `slint/host-globals.slint`: Theme, ThemePalette, Anim,
InterfaceStyle, SettingsStyle, ControlInput, SliderGesture, SheetItem and
SettingSyncInfo (the Settings sync row model, defined once in `sync-types.slint`
so hosts re-export it instead of redeclaring it).
Nova supplies those through its existing compiled shared library, preserving
native global identity, page factories and app-owned translation catalogs.
Other apps can provide a compatible source or compiled host contract.

`CategoryRow` is a library's category row in two looks, Underline and Sliding
track (`track`). It scrolls itself, follows a page swipe through `live`, `way`
and `progress`, and glides to a pick; hosts supply the names, counts and
selected index. `busy` marks the categories whose source is still searching;
the mark takes no room, so names do not move when it comes or goes. For counts
that change while the row is in use, `compact-counts` gives every badge one size
("99+" over 99) and `stale` dims the ones about to be replaced. A changed count
never re-centres the row; it only keeps the selected name in view, unless the
row was scrolled by hand.

### Charts and lists of amounts

These draw what the host has already worked out: fractions, colours by role and
finished texts. `picked` reports a choice and the page updates `selected`. Each
takes native focus, or a host that routes its own keys turns
`keyboard-focusable` off, sets `focused` and calls `step` or `move`.

- `BarChart` (`bar-chart.slint`) draws `ChartBar`s (label, tick, fraction, value,
  detail) over two grid lines, with the chosen bar named below. It is made for 7
  to about 31 bars; leave `tick` empty where names would not fit. New heights
  ease over, and bars that are new grow from the base line. `ChartReadout` is
  the line below on its own.
- `RankRow` (`rank-row.slint`) is one entry of a ranked list with a thin bar: a
  poster row, or one line with `compact`. `with-poster` keeps the poster's place
  while there is no picture. It takes focus and clicks only when `clickable`.
- `SplitBar` (`split-bar.slint`) divides a bar between 2 to 5 `SplitPart`s, with
  a gap between neighbours and a legend in the same order. `tone` is a colour
  role, not a colour.
- `DayGrid` (`day-grid.slint`) shows an image the host renders at `grid-width` x
  `grid-height` (cells of `cell`, `gap` apart) times the scale factor, so a year
  is one element rather than 372. It adds the labels, the chosen cell, the
  `HeatLevel` legend and a readout. `open` lists the cells that hold a day.

### Selecting several items

`SelectionBar` (`selection-bar.slint`) lies over the whole page and shows
`SelectionAction`s along the bottom edge, or in a floating bar from 720px
(`floating`). It moves in and out with `shown`, so keep it in place instead of
creating it on demand. `bar-top`, `bar-left` and `bar-span` place a menu or a
message above it. `SelectionHeader` is the page's title row meanwhile: close, the
count and Select all.

### Cinema look

`Theme.standard` is the Cinema palette both apps use: warm charcoal surfaces
(hue ~30°, low chroma) with the violet accent and a white focus ring; contrast
notes sit in `slint/theme.slint`. The default scrims (`assets/*-scrim.svg`) fade
to the same canvas. `slint/cinema.slint` holds the `Cinema` design tokens (type
scale, 4px spacing, gutters, the 76px rail, shape, focus, hairlines, status
pills), exported through `host-globals.slint` so hosts compile one instance.
Nova layers its TV sizes on top in its own `NovaTheme`.

`nova_ui_base::cinema` is the Rust half: the surface ramp, the eight accent
presets (`ACCENTS`, persisted by index, violet first), the `CardStyle`
(Rounded 12 / Soft 6 / Square 0) and `ButtonStyle` (Pill / Rounded 8 /
Square 2) presets with the Compact `card_gap`, and the `cinema_apply_accent!`,
`cinema_apply_background_tint!` and `cinema_apply_true_black!` macros that
derive the other looks from `Theme.standard` on the host's generated
`ThemePalette`. The optional `serde` feature serializes the presets in
snake_case, as the apps persist them.

Use `nova_ui_base::SLINT_SOURCE_DIR` with Slint's standard
`CompilerConfiguration::with_library_paths` to map `NovaUiBase` to the source
directory; map `NovaUiShared` to the host contract if it is not already a compiled
library. Components can then be imported from `@NovaUiBase/dropdown.slint`, etc.
The Cargo package also exposes `DEP_NOVAUIBASE_SLINT_SOURCE_DIR` metadata.
Nova's compiler extension reads that metadata for source-only imports, including
inline Slint fixtures. No second compiled global bundle is introduced.

`MenuItem`, `ChoiceDialog` and `ActionDialog` are the popup-style menu row and the centered confirm/action dialogs
(scale-and-fade entrance, whole-row `selected` state, keyboard selection); both dialogs report `choice`/`picked`
and cancel through callbacks and animate on the host's `open`.

`MenuSheet` rows and Cancel expose assistive-technology default actions, and
`Dropdown` rows draw their focus ring while the keyboard or a TV remote drives
the popup (`keyboard-input-enabled`), so hosts need no source patches for either.

`SettingsRow`, `PageHeader` and `TitleArtwork` are shared too, so the sync page
no longer imports its row from the host. `SettingsRow` reads the host's
`SettingsSync` and `InterfaceStyle` and shows the Settings search highlight only
when the host's `SettingsHighlight` global is enabled (`host-globals.slint` ships
a disabled one). `SettingsBackButton` answers the assistive-technology default
action.

App pages, navigation routing, domain models and Settings bridges stay in
each application. The shared `cache-settings-controls.slint` contains the
numeric and cache controls; app-specific settings rows, search highlighting
and persistence bridges remain application adapters.

## Image and chapter caches

Recipe key strings, FNV filename hashes, metadata and encoded image contents
are an on-disk format: keep them compatible with existing cache files.
Applications install paths/transport with `config::configure` and publish only
the image-related `config::CacheSettings` subset. Profile and video settings
remain app-owned. Existing processed-poster functions retain their names.

`DecodedCache` provides independently budgeted pixel LRUs, protected-key
priority, recency queries and eviction reports. `blob::Cache` stores bounded
encoded bytes using the same atomic variant container and usage/GC index;
the application supplies validation and optional transforms. No resizing or
decoding happens in the blob path, so native-resolution chapter pages and
application-specific codecs remain intact. `get` plus `generation` and
`put_if_current` support displaying original bytes before background encoding;
an existing valid entry is never overwritten by that conditional publication.

Retain a `gc::Worker` from `gc::start(directory, backend)` through orderly
shutdown. `Backend::policy` supplies per-directory disk enable/budget settings;
`eviction_group` makes all pages of a chapter one eviction unit. `Cache::pin`
leases and backend protected keys protect whole groups, including synthetic
active-group markers. Keep chapters and artwork in separate directories with
separate budgets to preserve plentiful small posters when chapter pages turn
over. `touch` and decoded hits update usage in memory; persistence is batched.
Do not point cache roots at durable downloads or imported original files.

The image cache also supports AVIF through `nova-image`. JPEG/WebP recipe keys
and their quality setting are unchanged; AVIF has its own quality default of
85. The codec exposes caller-bounded `inspect_avif`, `decode_avif` and
`encode_avif`, preserves native dimensions and alpha, and rejects unsupported
animation/transforms/bit depths. It uses a scalar portable decoder and encoder,
with the complete BSD-licensed patched decoder vendored once in Kit. See
[the codec notes](crates/image/CODECS.md). Existing files are
not reencoded merely by choosing AVIF; explicit maintenance remains app-owned.

AVIF encoding is **lossy**, including quality 100. rav1e 0.8.1 does not
implement lossless AV1; a pixel-roundtrip regression also checks RGB storage
at quality 100 rather than assuming that removing YCbCr conversion is enough.
Applications must not offer a lossless AVIF switch for this encoder.

`nova-image::ProgressiveJxlDecoder` accepts JPEG XL HTTP/file chunks and exposes
bounded provisional RGBA through an independently throttled `render_preview`.
Native header geometry stays stable. `validate_complete` is mandatory before
promoting a preview or committing a file; consumers can then drop this decoder
and use their existing final display path. `finish` instead returns validated
native pixels. See [the incremental codec contract](crates/image/CODECS.md#incremental-jpeg-xl)
for admission, unsupported features and framing/EOF behavior.

`nova-image::is_lossless_input` conservatively identifies PNG and WebP VP8L
for input-aware cache policies. An AVIF/JPEG XL signature alone cannot prove
that a source is lossless. `lossless_input_requires_original` identifies 16-bit
PNG, which the 8-bit processing path must retain rather than silently reducing
precision when lossless compression is requested. These helpers classify source
encoding; normal bounded image admission is still required.

## Shared file, archive and network helpers

`nova_storage::fs` holds the one durable `atomic_write` (unique sibling
temporary, file and directory fsync, owner-only on Unix), `private_dir` and
`available_bytes`; `nova-download` re-exports the capacity queries. Disposable
caches may ask for `Durability::File`; layouts whose recovery recognizes a fixed
temporary name use `atomic_write_via`.

`nova_storage::zip` (feature `zip`) opens untrusted archives against `Limits`
and a `Policy`. The `zip` crate folds duplicate central-directory records into
one name, so the reader walks the raw directory itself and refuses an archive
whose records disagree with the crate's view, before handing out any entry.
Addon packages, backups and comic imports all go through it. `Archive::open_streaming`
and `Archive::copy` add entries under a name prefix that are streamed instead of
buffered and are exempt from the byte limits (still counted and path-checked).

`nova-net` keeps the three transport rules the apps used to copy: `is_public_ip`,
`tls::client_config` (feature `rustls`, Android only: bundled Mozilla roots and
an explicit aws-lc-rs provider) and `redirect::https_only` (feature `reqwest`).
`read_capped` bounds any body or file read.

`nova_cache::gc::Marker` stores the "last cleanup" hint under one key and is
scoped to the cache directory it was written for. `nova_sync::stage`,
`stage_with` and `publish` clone the live store, mutate the clone and replace
the live store only after a durable commit; `replace_domain` restores a domain
to an exact record set.

`nova_sync::profiles::directory` owns the profile directory lifecycle both
applications used to copy: the `profiles` and `profile_deletions` domains, name
and record validation (`validate_record`, installed through the application's
`RecordPolicy`), listing, creation, and `Directory::retire`, which stages a
deletion (child tombstones, retirement marker, durable keys and baselines) on a
clone of the record owner and publishes it with one durable save. Cleanup of
profiles retired on a peer re-tombstones late children and removes this
device's data. Applications supply a `Host` for what only they know (their
write serializer, notifications, caches) and keep the selection, the preconditions
of a deletion and the user-facing messages.

`nova-backup` owns the backup container and its limits. Applications implement
`archive::Schema` (known components, payload validation, package validation);
applying and undoing a restore stay with each application. For an application
whose archive carries large files, `archive::Writer` writes the same container
incrementally and `archive::decode_reader` reads it from a seekable file; opaque
entries under `blobs/` are stored uncompressed and streamed, and the
application's own components declare and verify them.

## Android glue

`nova-android` keeps the JNI conventions both applications share. All Android
API calls stay in Java; Rust loads a class through the Application context's
class loader and calls a static method. The `context` module (feature `jni`,
which the applications enable for Android only) retains the Application, never
an Activity or `ndk-context`, so foreground startup and headless jobs feed one
slot. `with_app_context` clears a pending Java exception instead of leaving it
on an event-loop thread, `app_class` caches class lookups, and `files_dir`
supplies the storage path a job-only process needs before anything else runs.

`service::DownloadService` is the start/update/stop state machine of the
download foreground service: it starts on the first busy tick, refreshes the
notification at most once a second and stops on the falling edge. A start the
platform rejects clears the state so the next busy tick retries it. The
platform side is a `Driver`; `context::JniDriver` calls a Java class with static
`start`, `stop` and `update`. `slot::Slot` holds the one outstanding picker or
scan request whose answer arrives on a foreign thread.

`java::Names` renders the download service's Java source from one template
(package, class prefix, channel ID and wake-lock tag), and the in-app updater's
`{Prefix}UpdateInstaller` and `{Prefix}UpdateProvider`. cargo-apk2 compiles
`android/java` from a fixed directory, so each application keeps the rendered
file and checks in a test that it equals the rendering.

It also renders the camera scanner for pairing invites (`QrScanActivity`) and
the periodic background sync (`{Prefix}SyncJobService`), which load the
application's native library and call back into it. JNI derives those function
names from the package and the class, so every application exports its own;
`java::native_symbols` lists the names a rendered class needs, for a test that
finds a missing one before a device does. The manifest entries stay in each
application too.

`java::Topic` renders the three classes behind a periodic check that notifies
the user, such as Nova's release reminders. `job::PeriodicJob` schedules a
persisted job by interval, network and charging, and scheduling the same again
leaves a running pass alone; `job::Runs` gives each pass its own cancellation
and time limit. `notify::Notifications` asks for Android 13's permission and
posts, replaces or removes one notification per key. A tap comes back once
through `take_tap`, and only from the application's own notification; taps and
dismissals hand the notification's receipt to the application, also after
process death. What to check, what to say and what a receipt means stay in the
application. On a desktop build these calls do nothing.

`documents::Documents` reads files that belong to the user and never writes
one. `java::Names` renders its three classes, which have no native methods:
`{Prefix}Documents` opens a descriptor, lists one folder of a picked tree and
lists the videos the system knows; `{Prefix}DocumentPicker` asks for a file, a
folder or the videos permission while the calling worker thread waits; and
`{Prefix}OpenActivity` takes "Open with" from other applications, whose intent
is untrusted: only a `content://` address outside the application and a video
type pass. A listing that failed or is incomplete says so, since an empty one
would mean that the files are gone.

Everything but `context` builds on every host and is tested there. The JNI
code is exercised against a real JVM with a few stand-ins for the Android
framework, the periodic job, the notifications and the documents included: `cargo test -p
nova-android --features invocation --test jvm` (needs a JDK and a C compiler).

## In-app updates

`nova-update` is the whole updater both applications use. An application
describes itself once in a `Product` (display name, GitHub repository, release
file prefix such as `Nova` or `Nova-Reader`, its version, the AppImage temp
prefix, the Windows executable and the files its bundle must hold, and the
rendered Android installer class) and implements `flow::Host` for its window:
stored state, foreground/busy, About's status, the notice and the dialog, the
translated `flow::Text`s, opening a URL and quitting the event loop. It
creates one `flow::Updater`, wires its callbacks (`check`, `set_automatic`,
`release_requested`, `dialog_action`) and calls `tick` from a ~200 ms timer.

Installs follow the stable channel (GitHub's latest release) unless `set_beta`
turns on the beta one: the highest version among the 20 newest releases,
pre-releases such as `v0.0.90-beta.1` and stable ones alike. An application with
that switch also implements `Host::set_beta`. Its release workflow must publish
beta tags as GitHub pre-releases, and leaving beta never downgrades.

The release rules (`release`, `assets`, `state`), the folder checks
(`preflight`) and the Windows swap's file logic (`swap`) are plain Rust and run
in host tests. The `net` feature adds the blocking requests and the controller;
`jni` adds the Android calls, which go through the rendered installer class
(the provider serves `cache/updates` under `<package>.updates`; the manifest
needs `REQUEST_INSTALL_PACKAGES` and the provider entry). Windows applications
call `swap::helper_main` first in `main`: the new executable runs as the swap
helper. Linux applications call `appimage::wait_for_previous_instance` before
opening their database. Each start removes leftovers of an earlier update.

## Diagnostics

An application describes itself once in a `nova_diagnostics::Product` (names,
version, log file name, logcat tags, the variable that enables the startup
timeline, and its data folder) and calls, in this order: `startup_trace::begin`
as the first line of its entry point, `init` before anything can log or panic,
and once the data folder is known `last_exit::begin` and then `log_file::start`.
Android jobs that start without an Activity do the same without the timeline.

Everything on disk keeps the names both applications already use, so an update
loses nothing: `logs/<log_name>.log` with one rotated `.log.1` of at most 2 MB
each, and `session.json`, `last-panic.json` and `last-exit.json` in the data
folder. Credentials in URLs and bearer tokens are removed before a line reaches
the file, which the user may share.

The wording stays in the application: `last_exit::entry` asks for each sentence
through a closure over `last_exit::Text`, and `connectivity::start` reports
changes to a closure that publishes them on the UI thread. The Logs page is not
part of the crate.

## Development

### Nix

Use the same pinned Fenix stable toolchain and native headers as Linux CI:

```sh
nix develop
```

The flake copies Nova/Reader's existing `flake.lock` pins and Nova's host Rust
component list. Its default shell supplies Cargo, rustc, rustfmt, Clippy,
pkg-config, fontconfig/FreeType, CMake and stdenv's C/C++ compiler. Bundled WebP
uses that compiler; the scalar AVIF path needs no assembler or system codec.
Shells are exposed for `x86_64-linux`, `aarch64-linux` and `aarch64-darwin`.
They are development shells, rather than Nix package or release outputs.

For individual checks without entering the interactive shell, use
`nix develop --command cargo test --workspace --locked` and the corresponding
format/Clippy commands below. Linux CI runs these commands through the same
shell. Native Windows CI runs independently with stable Rust and MSVC so its
filesystem/file-lock tests exercise Windows itself.

Without Nix, Debian/Ubuntu developers need `pkg-config libfontconfig1-dev`
and a C/C++ toolchain before running the same Cargo checks. Windows developers
use stable Rust with the native MSVC build tools.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked -- -D warnings
cargo test --workspace --locked
```

Tests include storage migration/corruption/concurrency and cross-process reopen,
addon parsing/transport, HTTP/HLS transfers/rate limits, and standalone UI source
compilation against the minimal host contract. CI runs on Linux and Windows.

Consumers can select individual packages from a pinned Git revision:

```toml
[dependencies]
nova-storage = { git = "https://github.com/misobarisic/nova-kit", rev = "<commit-sha>" }
nova-download = { git = "https://github.com/misobarisic/nova-kit", rev = "<commit-sha>" }
```

Cargo discovers packages inside the workspace; Git dependencies need no `path`.
Publish a kit revision before updating consumers to pin new or changed packages.

## Local Nova development

Clone this repository beside Nova as `../nova-kit`. From the Nova checkout:

```sh
cp .cargo/local-kit.example.toml .cargo/local-kit.toml
cargo dev              # build with local kit sources
cargo dev-run          # build and run
cargo dev-release      # optimized build
cargo dev-release-run  # optimized build and run
```

The ignored config patches the Kit packages. Ordinary Cargo commands and
CI use the pinned Git dependencies. No global
Cargo configuration is needed. Local patches can change Nova's lockfile; keep
those changes out of commits and restore its Git-based lockfile for normal
`--locked` CI commands. An initial Git resolution may still need network access.


## JPEG XL

`nova-image` exposes `is_jpeg_xl`, `inspect_jxl`, `decode_jxl` and `encode_jxl`.
Decoding uses jxl-oxide 0.12.6. Encoding uses jixel 0.5.2,
with explicit `JxlEncoding::Lossless` or `JxlEncoding::Lossy { quality }` (1–100).
Both are pure Rust and single-threaded; native libjxl and SIMD/experimental encoder
features are disabled. Lossy alpha stays lossless. Input/output bounds are checked;
encoder transient working memory is additional, as with AVIF. Decoder still-page
limits and unsupported metadata/color layouts are documented in
[the codec notes](crates/image/CODECS.md). `nova-cache` can decode JPEG XL
sources and store either JPEG XL mode with an independent quality preference.


`transcode_jpeg_to_jxl` uses jixel's reversible JPEG coefficient path and retains
JPEG reconstruction boxes. It checks encoded size and dimensions before
transcoding and admits only the shared still-image decoder's supported subset.
The cache's opt-in `jxl_lossless_jpeg` defaults to false and applies only to JPEG
inputs that do not require resizing. Unsupported JPEGs and other images use the
selected normal encoder/quality. The false recipe omits the new field, preserving
existing keys. Tests reconstruct the original JPEG byte for byte using jxl-oxide.

## Cross-device sync

Wire structs, record keys, storage schema, ALPNs and the `NV1` invite encoding
are compatibility boundaries: postcard is not self-describing, so a wire change
needs a protocol version bump. The `playback` and `nova-progress` default
features keep Nova's wire/storage behavior, watch registers and remote playback
API; without them the engine does not depend on `nova-playback-api` or compile
the progress schema. Reader uses `default-features = false`, then
calls `configure_protocol(ProtocolConfig::reader())` before identity/store access
and `configure_record_policy` before record access. Reader tickets use `NR1`
and every Reader protocol uses the `nova-reader/` namespace. Namespace selection
is immutable; unrelated app records cannot enter through Nova pairing tickets
or ALPN negotiation. App adapters own domain identity, materialization, validation
and installation consent; shared package transport never grants install consent.

| Owner | Code and behavior |
| --- | --- |
| Kit `nova-sync` | Hybrid logical clocks, versioned records, tombstones, durable snapshots/baselines, delta exchange, authenticated peer membership/removal, invitations and confirmation codes, transfer status, retry/cadence and foreground/background engine ownership |
| Kit UI source components | Device/name/status controls, enable switch, sync-now action, auto-sync settings, local discovery, invite creation/join/cancel, pairing approval, peer list/removal and generic record inspector |
| Nova adapter | Movie/episode identities, watched/unwatched action registers, episode aliases, video remote control, profile directory and Nova-specific settings/materialization |
| Reader adapter | Source-local series/chapter/page identities, library/categories, chapter reading progress/completion/history/bookmarks, reader settings and source package policy |
| App platform layer | Storage directory, clipboard, QR scanner, lifecycle notifications and Android JobScheduler entry points |

Applications keep independent storage directories and one identity/engine
owner per process. Run `cargo test -p nova-sync --locked`, the same with
`--no-default-features`, and
`cargo clippy -p nova-sync --all-targets --locked -- -D warnings`.
