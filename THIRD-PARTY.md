# Third-party components

CleanCraft is built from the crates below. This list is generated from `Cargo.lock` for the target `x86_64-pc-windows-msvc`; do not edit it by hand:

```text
cargo run --example third_party
```

Every licence is on ArtCraft's allowlist (`standards/licences.md` in storytold/craft-contrib); the generator fails otherwise. Where a crate offers a choice (`OR`), CleanCraft uses it under an allowed alternative.

## Linked into cleancraft.exe

337 crates.

| Crate | Version | Licence | Source |
|---|---|---|---|
| accesskit | 0.25.2 | MIT OR Apache-2.0 | crates.io |
| accesskit_consumer | 0.39.3 | MIT OR Apache-2.0 | crates.io |
| accesskit_windows | 0.35.3 | MIT OR Apache-2.0 | crates.io |
| accesskit_winit | 0.34.3 | Apache-2.0 | crates.io |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | crates.io |
| adler32furious | 0.1.2 | MIT OR Apache-2.0 | crates.io |
| ahash | 0.8.17 | MIT OR Apache-2.0 | crates.io |
| allocator-api2 | 0.2.22 | MIT OR Apache-2.0 | crates.io |
| arboard | 3.7.0 | MIT OR Apache-2.0 | crates.io |
| arc-swap | 1.9.5 | MIT OR Apache-2.0 | crates.io |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 | crates.io |
| ash | 0.38.0+1.3.281 | MIT OR Apache-2.0 | crates.io |
| base64 | 0.23.1 | MIT OR Apache-2.0 | crates.io |
| bit-set | 0.10.0 | Apache-2.0 OR MIT | crates.io |
| bit-vec | 0.9.1 | Apache-2.0 OR MIT | crates.io |
| bitflags | 1.3.2 | MIT/Apache-2.0 | crates.io |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | crates.io |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | crates.io |
| block-buffer | 0.12.3 | MIT OR Apache-2.0 | crates.io |
| bstr | 1.14.0 | MIT OR Apache-2.0 | crates.io |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT | crates.io |
| byteorder-lite | 0.1.0 | Unlicense OR MIT | crates.io |
| bytes | 1.12.2 | MIT | crates.io |
| calendrical_calculations | 0.2.4 | Apache-2.0 | crates.io |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | crates.io |
| chrono | 0.4.46 | MIT OR Apache-2.0 | crates.io |
| clipboard-win | 5.5.1 | BSL-1.0 | crates.io |
| clru | 0.6.3 | MIT | crates.io |
| cobs | 0.3.0 | MIT OR Apache-2.0 | crates.io |
| codespan-reporting | 0.13.1 | Apache-2.0 | crates.io |
| color | 0.3.3 | Apache-2.0 OR MIT | crates.io |
| const-oid | 0.10.3 | Apache-2.0 OR MIT | crates.io |
| core_maths | 0.1.1 | MIT | crates.io |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | crates.io |
| cpufeatures | 0.3.2 | MIT OR Apache-2.0 | crates.io |
| craft-atomic | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-behavior | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-host | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-i18n | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-keymap | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-settings | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-theme | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-theme-store | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-tracked | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-win32 | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-window | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-xml | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 | crates.io |
| crossbeam-channel | 0.5.17 | MIT OR Apache-2.0 | crates.io |
| crossbeam-deque | 0.8.8 | MIT OR Apache-2.0 | crates.io |
| crossbeam-epoch | 0.9.21 | MIT OR Apache-2.0 | crates.io |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 | crates.io |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | crates.io |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 | crates.io |
| cursor-icon | 1.2.0 | MIT OR Apache-2.0 OR Zlib | crates.io |
| dashmap | 6.2.1 | MIT | crates.io |
| defmt | 0.3.101 | MIT OR Apache-2.0 | crates.io |
| defmt | 1.2.0 | MIT OR Apache-2.0 | crates.io |
| deranged | 0.5.9 | MIT OR Apache-2.0 | crates.io |
| digest | 0.10.7 | MIT OR Apache-2.0 | crates.io |
| digest | 0.11.3 | MIT OR Apache-2.0 | crates.io |
| dirs | 7.0.0 | MIT OR Apache-2.0 | crates.io |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 | crates.io |
| dpi | 0.1.2 | Apache-2.0 AND MIT | crates.io |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | crates.io |
| ecolor | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| eframe | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| egui | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| egui-wgpu | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| egui-winit | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| either | 1.19.0 | MIT OR Apache-2.0 | crates.io |
| emath | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| embedded-io | 0.4.0 | MIT OR Apache-2.0 | crates.io |
| embedded-io | 0.6.1 | MIT OR Apache-2.0 | crates.io |
| epaint | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| epaint_default_fonts | 0.37.0 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | crates.io |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | crates.io |
| error-code | 3.4.1 | BSL-1.0 | crates.io |
| euclid | 0.22.14 | MIT OR Apache-2.0 | crates.io |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 | crates.io |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 | crates.io |
| faster-hex | 2.2.0 | MIT | crates.io |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | crates.io |
| fax | 0.2.7 | MIT | crates.io |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | crates.io |
| fearless_simd | 0.4.1 | Apache-2.0 OR MIT | crates.io |
| filetime | 0.2.30 | MIT/Apache-2.0 | crates.io |
| fixed_decimal | 0.7.3 | Unicode-3.0 | crates.io |
| flate2 | 1.2.0 | MIT OR Apache-2.0 | crates.io |
| fnv | 1.0.7 | Apache-2.0 / MIT | crates.io |
| foldhash | 0.2.0 | Zlib | crates.io |
| font-types | 0.12.7 | MIT OR Apache-2.0 | crates.io |
| generic-array | 0.14.7 | MIT | crates.io |
| getrandom | 0.4.4 | MIT OR Apache-2.0 | crates.io |
| gix | 0.91.0 | MIT OR Apache-2.0 | crates.io |
| gix-actor | 0.45.0 | MIT OR Apache-2.0 | crates.io |
| gix-attributes | 0.38.0 | MIT OR Apache-2.0 | crates.io |
| gix-bitmap | 0.6.2 | MIT OR Apache-2.0 | crates.io |
| gix-chunk | 0.10.2 | MIT OR Apache-2.0 | crates.io |
| gix-command | 0.12.2 | MIT OR Apache-2.0 | crates.io |
| gix-commitgraph | 0.43.0 | MIT OR Apache-2.0 | crates.io |
| gix-config | 0.63.0 | MIT OR Apache-2.0 | crates.io |
| gix-config-value | 0.21.2 | MIT OR Apache-2.0 | crates.io |
| gix-date | 0.19.0 | MIT OR Apache-2.0 | crates.io |
| gix-diff | 0.71.0 | MIT OR Apache-2.0 | crates.io |
| gix-dir | 0.33.0 | MIT OR Apache-2.0 | crates.io |
| gix-discover | 0.58.0 | MIT OR Apache-2.0 | crates.io |
| gix-encoding | 0.1.0 | MIT OR Apache-2.0 | crates.io |
| gix-error | 0.5.3 | MIT OR Apache-2.0 | crates.io |
| gix-filter | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| gix-fs | 1.0.0 | MIT OR Apache-2.0 | crates.io |
| gix-glob | 0.30.0 | MIT OR Apache-2.0 | crates.io |
| gix-hash | 0.29.0 | MIT OR Apache-2.0 | crates.io |
| gix-hashtable | 0.19.0 | MIT OR Apache-2.0 | crates.io |
| gix-ignore | 0.25.0 | MIT OR Apache-2.0 | crates.io |
| gix-imara-diff | 0.3.4 | Apache-2.0 | crates.io |
| gix-index | 0.59.0 | MIT OR Apache-2.0 | crates.io |
| gix-lock | 27.0.0 | MIT OR Apache-2.0 | crates.io |
| gix-note | 0.4.0 | MIT OR Apache-2.0 | crates.io |
| gix-object | 0.67.0 | MIT OR Apache-2.0 | crates.io |
| gix-odb | 0.88.0 | MIT OR Apache-2.0 | crates.io |
| gix-pack | 0.78.0 | MIT OR Apache-2.0 | crates.io |
| gix-packetline | 0.24.2 | MIT OR Apache-2.0 | crates.io |
| gix-parallel | 0.50.2 | MIT OR Apache-2.0 | crates.io |
| gix-path | 0.14.2 | MIT OR Apache-2.0 | crates.io |
| gix-pathspec | 0.23.0 | MIT OR Apache-2.0 | crates.io |
| gix-protocol | 0.69.0 | MIT OR Apache-2.0 | crates.io |
| gix-quote | 0.10.2 | MIT OR Apache-2.0 | crates.io |
| gix-ref | 0.70.0 | MIT OR Apache-2.0 | crates.io |
| gix-refspec | 0.48.0 | MIT OR Apache-2.0 | crates.io |
| gix-revision | 0.53.0 | MIT OR Apache-2.0 | crates.io |
| gix-revwalk | 0.39.0 | MIT OR Apache-2.0 | crates.io |
| gix-sec | 0.17.0 | MIT OR Apache-2.0 | crates.io |
| gix-shallow | 0.16.0 | MIT OR Apache-2.0 | crates.io |
| gix-status | 0.38.0 | MIT OR Apache-2.0 | crates.io |
| gix-submodule | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| gix-tempfile | 27.0.0 | MIT OR Apache-2.0 | crates.io |
| gix-trace | 0.3.2 | MIT OR Apache-2.0 | crates.io |
| gix-transport | 0.63.0 | MIT OR Apache-2.0 | crates.io |
| gix-traverse | 0.65.0 | MIT OR Apache-2.0 | crates.io |
| gix-url | 0.41.0 | MIT OR Apache-2.0 | crates.io |
| gix-utils | 0.5.3 | MIT OR Apache-2.0 | crates.io |
| gix-validate | 0.13.2 | MIT OR Apache-2.0 | crates.io |
| gix-worktree | 0.60.0 | MIT OR Apache-2.0 | crates.io |
| gix-worktree-stream | 0.40.0 | MIT OR Apache-2.0 | crates.io |
| gix-zlib | 0.4.1 | MIT OR Apache-2.0 | crates.io |
| glifo | 0.3.0 | Apache-2.0 OR MIT | crates.io |
| glow | 0.17.0 | MIT OR Apache-2.0 OR Zlib | crates.io |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 | crates.io |
| gpu-allocator | 0.28.0 | MIT OR Apache-2.0 | crates.io |
| guillotiere | 0.7.0 | MIT/Apache-2.0 | crates.io |
| half | 2.7.1 | MIT OR Apache-2.0 | crates.io |
| harfrust | 0.12.0 | MIT | crates.io |
| hashbrown | 0.14.5 | MIT OR Apache-2.0 | crates.io |
| hashbrown | 0.16.1 | MIT OR Apache-2.0 | crates.io |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | crates.io |
| hashlink | 0.12.3 | MIT OR Apache-2.0 | crates.io |
| hybrid-array | 0.4.16 | MIT OR Apache-2.0 | crates.io |
| icu_calendar | 2.3.0 | Unicode-3.0 | crates.io |
| icu_collections | 2.3.0 | Unicode-3.0 | crates.io |
| icu_datetime | 2.3.0 | Unicode-3.0 | crates.io |
| icu_decimal | 2.3.0 | Unicode-3.0 | crates.io |
| icu_locale_core | 2.3.0 | Unicode-3.0 | crates.io |
| icu_locale_fallback | 2.3.0 | Unicode-3.0 | crates.io |
| icu_locale_fallback_data | 2.3.0 | Unicode-3.0 | crates.io |
| icu_normalizer | 2.3.0 | Unicode-3.0 | crates.io |
| icu_normalizer_data | 2.3.0 | Unicode-3.0 | crates.io |
| icu_pattern | 0.5.1 | Unicode-3.0 | crates.io |
| icu_plurals | 2.3.0 | Unicode-3.0 | crates.io |
| icu_properties | 2.3.0 | Unicode-3.0 | crates.io |
| icu_properties_data | 2.3.0 | Unicode-3.0 | crates.io |
| icu_provider | 2.3.1 | Unicode-3.0 | crates.io |
| icu_provider_adapters | 2.3.0 | Unicode-3.0 | crates.io |
| icu_provider_blob | 2.3.0 | Unicode-3.0 | crates.io |
| icu_time | 2.3.0 | Unicode-3.0 | crates.io |
| image | 0.25.10 | MIT OR Apache-2.0 | crates.io |
| indexmap | 2.15.0 | Apache-2.0 OR MIT | crates.io |
| itertools | 0.15.0 | MIT OR Apache-2.0 | crates.io |
| itoa | 1.0.19 | MIT OR Apache-2.0 | crates.io |
| jiff | 1.1.1 | Unlicense OR MIT | crates.io |
| jiff-core | 1.1.1 | Unlicense OR MIT | crates.io |
| jiff-tzdb | 1.0.0 | Unlicense OR MIT | crates.io |
| jiff-tzdb-platform | 1.0.0 | Unlicense OR MIT | crates.io |
| khronos-egl | 6.0.0 | MIT/Apache-2.0 | crates.io |
| kurbo | 0.13.2 | Apache-2.0 OR MIT | crates.io |
| libc | 0.2.192 | MIT OR Apache-2.0 | crates.io |
| libloading | 0.8.9 | ISC | crates.io |
| libm | 0.2.16 | MIT | crates.io |
| libsqlite3-sys | 0.41.0 | MIT | crates.io |
| linebender_resource_handle | 0.1.1 | Apache-2.0 OR MIT | crates.io |
| litemap | 0.8.3 | Unicode-3.0 | crates.io |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | crates.io |
| lock_api | 0.5.0 | MIT OR Apache-2.0 | crates.io |
| log | 0.4.35 | MIT OR Apache-2.0 | crates.io |
| memchr | 2.8.4 | Unlicense OR MIT | crates.io |
| memmap2 | 0.9.12 | MIT OR Apache-2.0 | crates.io |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | crates.io |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | crates.io |
| moxcms | 0.8.2 | BSD-3-Clause OR Apache-2.0 | crates.io |
| naga | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| naga-types | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| nohash-hasher | 0.2.0 | Apache-2.0 OR MIT | crates.io |
| nonempty | 0.12.0 | MIT | crates.io |
| num-conv | 0.2.2 | MIT OR Apache-2.0 | crates.io |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | crates.io |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | crates.io |
| option-ext | 0.2.0 | MPL-2.0 | crates.io |
| ordered-float | 5.5.1 | MIT | crates.io |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | crates.io |
| parking_lot | 0.13.0 | MIT OR Apache-2.0 | crates.io |
| parking_lot_core | 0.10.0 | MIT OR Apache-2.0 | crates.io |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 | crates.io |
| peniko | 0.6.1 | Apache-2.0 OR MIT | crates.io |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | crates.io |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT | crates.io |
| png | 0.18.1 | MIT OR Apache-2.0 | crates.io |
| pollster | 1.0.3 | MIT OR Apache-2.0 | crates.io |
| polycool | 0.4.0 | MIT OR Apache-2.0 | crates.io |
| postcard | 1.2.0 | MIT OR Apache-2.0 | crates.io |
| potential_utf | 0.1.6 | Unicode-3.0 | crates.io |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 | crates.io |
| presser | 0.3.1 | MIT OR Apache-2.0 | crates.io |
| prodash | 31.0.1 | MIT | crates.io |
| profiling | 1.0.18 | MIT OR Apache-2.0 | crates.io |
| pxfm | 0.2.4 | BSD-3-Clause OR Apache-2.0 | crates.io |
| quick-error | 2.0.1 | MIT/Apache-2.0 | crates.io |
| quick-xml | 0.41.0 | MIT | crates.io |
| range-alloc | 0.1.5 | MIT OR Apache-2.0 | crates.io |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | crates.io |
| read-fonts | 0.41.0 | MIT OR Apache-2.0 | crates.io |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | crates.io |
| renderdoc-sys | 1.1.0 | MIT OR Apache-2.0 | crates.io |
| rfd | 0.17.2 | MIT | crates.io |
| rusqlite | 0.44.0 | MIT | crates.io |
| rustc-hash | 1.1.0 | Apache-2.0/MIT | crates.io |
| rustc-hash | 2.1.5 | Apache-2.0 OR MIT | crates.io |
| same-file | 1.0.6 | Unlicense/MIT | crates.io |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | crates.io |
| self_cell | 1.3.0 | Apache-2.0 OR GPL-2.0-only | crates.io |
| serde | 1.0.230 | MIT OR Apache-2.0 | crates.io |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | crates.io |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | crates.io |
| serde_spanned | 1.1.3 | MIT OR Apache-2.0 | crates.io |
| sha1dc | 0.1.5 | MIT OR Apache-2.0 | crates.io |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | crates.io |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | crates.io |
| simd-adler32 | 0.3.10 | MIT | crates.io |
| sirocco | 0.4.3 | MIT OR Apache-2.0 | crates.io |
| skrifa | 0.44.0 | MIT OR Apache-2.0 | crates.io |
| smallvec | 1.16.7 | MIT OR Apache-2.0 | crates.io |
| smol_str | 0.2.2 | MIT OR Apache-2.0 | crates.io |
| spirv | 0.4.0+sdk-1.4.341.0 | Apache-2.0 | crates.io |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 | crates.io |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 | crates.io |
| sys-locale | 0.3.2 | MIT OR Apache-2.0 | crates.io |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | crates.io |
| termcolor | 1.4.1 | Unlicense OR MIT | crates.io |
| thiserror | 2.0.24 | MIT OR Apache-2.0 | crates.io |
| tiff | 0.11.3 | MIT | crates.io |
| time | 0.3.55 | MIT OR Apache-2.0 | crates.io |
| time-core | 0.1.9 | MIT OR Apache-2.0 | crates.io |
| tinystr | 0.8.5 | Unicode-3.0 | crates.io |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT | crates.io |
| toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | crates.io |
| toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | crates.io |
| toml_edit | 0.25.22+spec-1.1.0 | MIT OR Apache-2.0 | crates.io |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | crates.io |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | crates.io |
| tracing | 0.1.45 | MIT | crates.io |
| tracing-core | 0.1.37 | MIT | crates.io |
| type-map | 0.5.1 | MIT/Apache-2.0 | crates.io |
| typenum | 1.20.1 | MIT OR Apache-2.0 | crates.io |
| unicode-bidi | 0.3.18 | MIT OR Apache-2.0 | crates.io |
| unicode-bom | 2.0.3 | Apache-2.0 | crates.io |
| unicode-general-category | 1.1.0 | Apache-2.0 | crates.io |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | crates.io |
| unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | crates.io |
| unicode-properties | 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 | crates.io |
| unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 | crates.io |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | crates.io |
| utf16_iter | 1.1.0 | Apache-2.0 OR MIT | crates.io |
| utf8_iter | 1.1.0 | Apache-2.0 OR MIT | crates.io |
| utf_types | 1.0.0 | Apache-2.0 OR MIT | crates.io |
| uuid | 1.30.0 | Apache-2.0 OR MIT | crates.io |
| vello_common | 0.2.0 | Apache-2.0 OR MIT | crates.io |
| vello_cpu | 0.2.0 | Apache-2.0 OR MIT | crates.io |
| walkdir | 2.5.1 | Unlicense/MIT | crates.io |
| web-time | 1.1.0 | MIT OR Apache-2.0 | crates.io |
| weezl | 0.1.12 | MIT OR Apache-2.0 | crates.io |
| wgpu | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| wgpu-core | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| wgpu-core-deps-windows-linux-android | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| wgpu-hal | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| wgpu-naga-bridge | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| wgpu-types | 30.0.2 | MIT OR Apache-2.0 | crates.io |
| winapi-util | 0.1.11 | Unlicense OR MIT | crates.io |
| windows | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows | 0.62.2 | MIT OR Apache-2.0 | crates.io |
| windows-collections | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | crates.io |
| windows-core | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | crates.io |
| windows-future | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | crates.io |
| windows-link | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | crates.io |
| windows-numerics | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | crates.io |
| windows-reference | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-registry | 0.6.1 | MIT OR Apache-2.0 | crates.io |
| windows-result | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | crates.io |
| windows-strings | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | crates.io |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-sys | 0.52.0 | MIT OR Apache-2.0 | crates.io |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | crates.io |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 | crates.io |
| windows-threading | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | crates.io |
| windows-time | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 | crates.io |
| winit | 0.30.13 | Apache-2.0 | crates.io |
| winnow | 1.0.5 | MIT | crates.io |
| winreg | 0.56.0 | MIT | crates.io |
| winsafe | 0.0.29 | MIT | crates.io |
| write16 | 1.0.0 | Apache-2.0 OR MIT | crates.io |
| writeable | 0.6.4 | Unicode-3.0 | crates.io |
| yoke | 0.8.4 | Unicode-3.0 | crates.io |
| zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | crates.io |
| zerofrom | 0.1.8 | Unicode-3.0 | crates.io |
| zerotrie | 0.2.5 | Unicode-3.0 | crates.io |
| zerovec | 0.11.9 | Unicode-3.0 | crates.io |
| zlib-rs | 0.6.10 | Zlib | crates.io |
| zmij | 1.0.23 | MIT | crates.io |
| zune-core | 0.5.6 | MIT OR Apache-2.0 OR Zlib | crates.io |
| zune-jpeg | 0.5.19 | MIT OR Apache-2.0 OR Zlib | crates.io |

## Used while building (build scripts and procedural macros; not part of the exe)

45 crates.

| Crate | Version | Licence | Source |
|---|---|---|---|
| alloc-no-stdlib | 3.0.0 | BSD-3-Clause | crates.io |
| alloc-stdlib | 0.3.0 | BSD-3-Clause | crates.io |
| autocfg | 1.5.2 | Apache-2.0 OR MIT | crates.io |
| brotli | 9.1.6 | BSD-3-Clause AND MIT | crates.io |
| brotli-decompressor | 6.4.2 | BSD-3-Clause/MIT | crates.io |
| bytemuck_derive | 1.12.1 | Zlib OR Apache-2.0 OR MIT | crates.io |
| cc | 1.16.0 | MIT OR Apache-2.0 | crates.io |
| cfg_aliases | 0.2.2 | MIT | crates.io |
| craft-i18n-build | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| craft-ui-macros | 0.1.0 | MIT OR Apache-2.0 | https://github.com/storytold/craft-libs |
| defmt-macros | 1.2.0 | MIT OR Apache-2.0 | crates.io |
| defmt-parser | 1.1.0 | MIT OR Apache-2.0 | crates.io |
| displaydoc | 0.2.7 | MIT OR Apache-2.0 | crates.io |
| document-features | 0.2.12 | MIT OR Apache-2.0 | crates.io |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 | crates.io |
| gix-macros | 0.2.2 | MIT OR Apache-2.0 | crates.io |
| gl_generator | 0.14.0 | Apache-2.0 | crates.io |
| jiff-static | 1.1.1 | Unlicense OR MIT | crates.io |
| jobserver | 0.1.36 | MIT OR Apache-2.0 | crates.io |
| khronos_api | 3.1.0 | Apache-2.0 | crates.io |
| litrs | 1.1.0 | MIT OR Apache-2.0 | crates.io |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | crates.io |
| proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 | crates.io |
| proc-macro2 | 1.0.112 | MIT OR Apache-2.0 | crates.io |
| quote | 1.0.47 | MIT OR Apache-2.0 | crates.io |
| rustversion | 1.0.23 | MIT OR Apache-2.0 | crates.io |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | crates.io |
| shlex | 2.0.1 | MIT OR Apache-2.0 | crates.io |
| syn | 2.0.119 | MIT OR Apache-2.0 | crates.io |
| syn | 3.0.10 | MIT OR Apache-2.0 | crates.io |
| synstructure | 0.14.0 | MIT | crates.io |
| thiserror-impl | 2.0.24 | MIT OR Apache-2.0 | crates.io |
| tracing-attributes | 0.1.32 | MIT | crates.io |
| vcpkg | 0.2.15 | MIT/Apache-2.0 | crates.io |
| version_check | 0.9.5 | MIT/Apache-2.0 | crates.io |
| windows-implement | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 | crates.io |
| windows-interface | 0.101.0 | MIT OR Apache-2.0 | crates.io |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 | crates.io |
| winresource | 0.1.34 | MIT | crates.io |
| xml-rs | 0.8.29 | MIT | crates.io |
| yoke-derive | 0.8.4 | Unicode-3.0 | crates.io |
| zerocopy-derive | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | crates.io |
| zerofrom-derive | 0.1.8 | Unicode-3.0 | crates.io |
| zerovec-derive | 0.11.7 | Unicode-3.0 | crates.io |

## Used only by the tests, the icon generator and the page renders (not part of the exe)

11 crates.

| Crate | Version | Licence | Source |
|---|---|---|---|
| anyhow | 1.0.105 | MIT OR Apache-2.0 | crates.io |
| colored | 2.2.0 | MPL-2.0 | crates.io |
| dify | 0.8.0 | MIT | crates.io |
| egui_kittest | 0.37.0 | MIT OR Apache-2.0 | crates.io |
| getopts | 0.2.24 | MIT OR Apache-2.0 | crates.io |
| kittest | 0.5.0 | MIT OR Apache-2.0 | crates.io |
| lazy_static | 1.5.1 | MIT OR Apache-2.0 | crates.io |
| open | 5.4.5 | MIT | crates.io |
| rayon | 1.12.0 | MIT OR Apache-2.0 | crates.io |
| rayon-core | 1.13.0 | MIT OR Apache-2.0 | crates.io |
| windows-sys | 0.59.0 | MIT OR Apache-2.0 | crates.io |

## MPL-2.0 crates in cleancraft.exe

These crates are under the Mozilla Public License 2.0 and are used unmodified, as published. Their source code, with its licence and notice files, is the published crate:

- `option-ext` 0.2.0: <https://crates.io/crates/option-ext/0.2.0>

The fonts and other assets that come with these crates are listed in `ATTRIBUTION.md`.
