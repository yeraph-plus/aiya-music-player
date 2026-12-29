# Rust 依赖清单（自动生成，勿手改）

生成时间：2026-11-19　条目数：588
生成命令：`node tools/gen-notices.mjs`
> 2026-12-30 手工订正：自研 crate 清单随 docs/80 解耦删掉
> aiya-beets-client / aiya-beets-store / aiya-host-core 三个 crate（10→7）。
> 本机无 cargo，未重跑生成脚本；下次在有工具链的环境重跑时以脚本输出为准。

本仓库自有的 7 个 crate（aiya-audio-host@0.4.0、aiya-audio@0.4.0、aiya-data@0.4.0、aiya-dto@0.4.0、aiya-player@0.4.0、aiya-server@0.4.0、aiya@0.4.0）以 GPL-3.0-or-later 发布，
不在此表内。下表为 crates.io 上的第三方依赖，均已静态链接进 `aiya-music.exe`
或 `aiya-audio-host.exe`。

## 许可分布

| 许可 | 条目数 |
|---|---|
| MIT OR Apache-2.0 | 261 |
| MIT | 140 |
| Apache-2.0 OR MIT | 50 |
| MIT/Apache-2.0 | 20 |
| MPL-2.0 | 18 |
| Unicode-3.0 | 18 |
| Zlib OR Apache-2.0 OR MIT | 17 |
| Unlicense OR MIT | 11 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 5 |
| BSD-3-Clause | 4 |
| Apache-2.0/MIT | 4 |
| MIT OR Apache-2.0 OR Zlib | 4 |
| ISC | 3 |
| MIT / Apache-2.0 | 2 |
| Zlib | 2 |
| MIT OR Zlib OR Apache-2.0 | 2 |
| BSD-3-Clause OR Apache-2.0 | 2 |
| BSD-3-Clause OR MIT OR Apache-2.0 | 2 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | 2 |
| Unlicense/MIT | 2 |
| Apache-2.0 | 2 |
| CDLA-Permissive-2.0 | 2 |
| BSD-2-Clause OR Apache-2.0 OR MIT | 2 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| BSD-3-Clause AND MIT | 1 |
| BSD-3-Clause/MIT | 1 |
| Apache-2.0 AND MIT | 1 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 1 |
| (Apache-2.0 OR MIT) AND BSD-3-Clause | 1 |
| Apache-2.0 / MIT | 1 |
| MIT AND BSD-3-Clause | 1 |
| Apache-2.0 AND ISC | 1 |
| Apache-2.0 OR ISC OR MIT | 1 |
| Apache-2.0 OR BSL-1.0 | 1 |
| Apache-2.0 WITH LLVM-exception | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |

## 全量清单

| crate | 版本 | 许可 | 仓库 |
|---|---|---|---|
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | github.com/oyvindln/adler2 |
| aho-corasick | 1.1.5 | Unlicense OR MIT | github.com/BurntSushi/aho-corasick |
| alloc-no-stdlib | 3.0.0 | BSD-3-Clause | github.com/dropbox/rust-alloc-no-stdlib |
| alloc-stdlib | 0.3.0 | BSD-3-Clause | github.com/dropbox/rust-alloc-no-stdlib |
| android_system_properties | 0.1.6 | MIT OR Apache-2.0 | github.com/nical/android_system_properties |
| anyhow | 1.0.104 | MIT OR Apache-2.0 | github.com/dtolnay/anyhow |
| arrayvec | 0.7.8 | MIT OR Apache-2.0 | github.com/bluss/arrayvec |
| async-broadcast | 0.7.2 | MIT OR Apache-2.0 | github.com/smol-rs/async-broadcast |
| async-channel | 2.5.0 | Apache-2.0 OR MIT | github.com/smol-rs/async-channel |
| async-executor | 1.14.1 | Apache-2.0 OR MIT | github.com/smol-rs/async-executor |
| async-io | 2.6.0 | Apache-2.0 OR MIT | github.com/smol-rs/async-io |
| async-lock | 3.5.0 | Apache-2.0 OR MIT | github.com/smol-rs/async-lock |
| async-process | 2.5.0 | Apache-2.0 OR MIT | github.com/smol-rs/async-process |
| async-recursion | 1.2.0 | MIT OR Apache-2.0 | github.com/dcchut/async-recursion |
| async-signal | 0.2.14 | Apache-2.0 OR MIT | github.com/smol-rs/async-signal |
| async-task | 4.7.1 | Apache-2.0 OR MIT | github.com/smol-rs/async-task |
| async-trait | 0.1.92 | MIT OR Apache-2.0 | github.com/dtolnay/async-trait |
| atk | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| atk-sys | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT | github.com/smol-rs/atomic-waker |
| autocfg | 1.5.1 | Apache-2.0 OR MIT | github.com/cuviper/autocfg |
| axum | 0.8.9 | MIT | github.com/tokio-rs/axum |
| axum-core | 0.5.6 | MIT | github.com/tokio-rs/axum |
| base64 | 0.21.7 | MIT OR Apache-2.0 | github.com/marshallpierce/rust-base64 |
| base64 | 0.22.1 | MIT OR Apache-2.0 | github.com/marshallpierce/rust-base64 |
| base64 | 0.23.1 | MIT OR Apache-2.0 | github.com/marshallpierce/rust-base64 |
| bit-set | 0.8.0 | Apache-2.0 OR MIT | github.com/contain-rs/bit-set |
| bit-vec | 0.8.0 | Apache-2.0 OR MIT | github.com/contain-rs/bit-vec |
| bitflags | 1.3.2 | MIT/Apache-2.0 | github.com/bitflags/bitflags |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | github.com/bitflags/bitflags |
| block | 0.1.6 | MIT | github.com/SSheldon/rust-block |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | github.com/RustCrypto/utils |
| block2 | 0.6.2 | MIT | github.com/madsmtm/objc2 |
| blocking | 1.7.0 | Apache-2.0 OR MIT | github.com/smol-rs/blocking |
| brotli | 9.1.1 | BSD-3-Clause AND MIT | github.com/dropbox/rust-brotli |
| brotli-decompressor | 6.2.0 | BSD-3-Clause/MIT | github.com/dropbox/rust-brotli-decompressor |
| bs58 | 0.5.1 | MIT/Apache-2.0 | github.com/Nullus157/bs58-rs |
| bumpalo | 3.20.3 | MIT OR Apache-2.0 | github.com/fitzgen/bumpalo |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT | github.com/Lokathor/bytemuck |
| byteorder | 1.5.0 | Unlicense OR MIT | github.com/BurntSushi/byteorder |
| byteorder-lite | 0.1.0 | Unlicense OR MIT | github.com/image-rs/byteorder-lite |
| bytes | 1.12.1 | MIT | github.com/tokio-rs/bytes |
| cairo-rs | 0.18.5 | MIT | github.com/gtk-rs/gtk-rs-core |
| cairo-sys-rs | 0.18.2 | MIT | github.com/gtk-rs/gtk-rs-core |
| camino | 1.2.6 | MIT OR Apache-2.0 | github.com/camino-rs/camino |
| cargo_metadata | 0.19.2 | MIT | github.com/oli-obk/cargo_metadata |
| cargo_toml | 1.0.1 | Apache-2.0 OR MIT | gitlab.com/lib.rs/cargo_toml |
| cargo-platform | 0.1.9 | MIT OR Apache-2.0 | github.com/rust-lang/cargo |
| cc | 1.11.0 | MIT OR Apache-2.0 | github.com/rust-lang/cc-rs |
| cesu8 | 1.1.0 | Apache-2.0/MIT | github.com/emk/cesu8-rs |
| cfb | 0.14.0 | MIT | github.com/mdsteele/rust-cfb |
| cfg_aliases | 0.2.2 | MIT | github.com/katharostech/cfg_aliases |
| cfg-expr | 0.15.8 | MIT OR Apache-2.0 | github.com/EmbarkStudios/cfg-expr |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | github.com/rust-lang/cfg-if |
| chrono | 0.4.45 | MIT OR Apache-2.0 | github.com/chronotope/chrono |
| cocoa | 0.24.1 | MIT / Apache-2.0 | github.com/servo/core-foundation-rs |
| cocoa-foundation | 0.1.2 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| color_quant | 1.1.0 | MIT | github.com/image-rs/color_quant.git |
| combine | 4.6.9 | MIT | github.com/Marwes/combine |
| concurrent-queue | 2.5.0 | Apache-2.0 OR MIT | github.com/smol-rs/concurrent-queue |
| cookie | 0.18.2 | MIT OR Apache-2.0 | github.com/SergioBenitez/cookie-rs |
| core_detect | 1.0.0 | MIT/Apache-2.0 | github.com/thomcc/core_detect |
| core-foundation | 0.10.1 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| core-foundation | 0.9.4 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| core-graphics | 0.22.3 | MIT / Apache-2.0 | github.com/servo/core-foundation-rs |
| core-graphics | 0.25.0 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| core-graphics-types | 0.1.3 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| core-graphics-types | 0.2.0 | MIT OR Apache-2.0 | github.com/servo/core-foundation-rs |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | github.com/RustCrypto/utils |
| crc32fast | 1.5.4 | MIT OR Apache-2.0 | github.com/srijs/rust-crc32fast |
| crossbeam-channel | 0.5.17 | MIT OR Apache-2.0 | github.com/crossbeam-rs/crossbeam |
| crossbeam-deque | 0.8.8 | MIT OR Apache-2.0 | github.com/crossbeam-rs/crossbeam |
| crossbeam-epoch | 0.9.21 | MIT OR Apache-2.0 | github.com/crossbeam-rs/crossbeam |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 | github.com/crossbeam-rs/crossbeam |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | github.com/RustCrypto/traits |
| cssparser | 0.37.0 | MPL-2.0 | github.com/servo/rust-cssparser |
| cssparser-macros | 0.7.1 | MPL-2.0 | github.com/servo/rust-cssparser |
| ctor | 1.0.13 | Apache-2.0 OR MIT | github.com/mmastrac/linktime |
| darling | 0.24.1 | MIT | github.com/TedDriggs/darling |
| darling_core | 0.24.1 | MIT | github.com/TedDriggs/darling |
| darling_macro | 0.24.1 | MIT | github.com/TedDriggs/darling |
| data-encoding | 2.11.1 | MIT | github.com/ia0/data-encoding |
| dbus | 0.9.12 | Apache-2.0/MIT | github.com/diwic/dbus-rs |
| dbus-crossroads | 0.5.3 | Apache-2.0/MIT | github.com/diwic/dbus-rs/ |
| defmt | 1.2.0 | MIT OR Apache-2.0 | github.com/knurling-rs/defmt |
| defmt-macros | 1.2.0 | MIT OR Apache-2.0 | github.com/knurling-rs/defmt |
| defmt-parser | 1.1.0 | MIT OR Apache-2.0 | github.com/knurling-rs/defmt |
| deranged | 0.5.9 | MIT OR Apache-2.0 | github.com/jhpratt/deranged |
| derive_more | 2.1.1 | MIT | github.com/JelteF/derive_more |
| derive_more-impl | 2.1.1 | MIT | github.com/JelteF/derive_more |
| digest | 0.10.7 | MIT OR Apache-2.0 | github.com/RustCrypto/traits |
| dirs | 7.0.0 | MIT OR Apache-2.0 | codeberg.org/dirs/dirs-rs |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 | github.com/dirs-dev/dirs-sys-rs |
| dispatch | 0.2.0 | MIT | github.com/SSheldon/rust-dispatch |
| dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| displaydoc | 0.2.7 | MIT OR Apache-2.0 | github.com/yaahc/displaydoc |
| dlopen2 | 0.8.2 | MIT | github.com/OpenByteDev/dlopen2 |
| dlopen2_derive | 0.4.3 | MIT | github.com/OpenByteDev/dlopen2 |
| dom_query | 0.28.0 | MIT | github.com/niklak/dom_query |
| dpi | 0.1.2 | Apache-2.0 AND MIT | github.com/rust-windowing/winit |
| dtoa | 1.0.11 | MIT OR Apache-2.0 | github.com/dtolnay/dtoa |
| dtoa-short | 0.3.5 | MPL-2.0 | github.com/upsuper/dtoa-short |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | gitlab.com/kornelski/dunce |
| dyn-clone | 1.0.20 | MIT OR Apache-2.0 | github.com/dtolnay/dyn-clone |
| either | 1.19.0 | MIT OR Apache-2.0 | github.com/rayon-rs/either |
| embed_plist | 1.2.2 | MIT OR Apache-2.0 | github.com/nvzqz/embed-plist-rs |
| embed-resource | 3.0.12 | MIT | github.com/nabijaczleweli/rust-embed-resource |
| encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | github.com/hsivonen/encoding_rs |
| endi | 1.1.1 | MIT | github.com/zeenix/endi |
| enumflags2 | 0.7.12 | MIT OR Apache-2.0 | github.com/meithecatte/enumflags2 |
| enumflags2_derive | 0.7.12 | MIT OR Apache-2.0 | github.com/meithecatte/enumflags2 |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | github.com/indexmap-rs/equivalent |
| erased-serde | 0.4.11 | MIT OR Apache-2.0 | github.com/dtolnay/erased-serde |
| errno | 0.3.14 | MIT OR Apache-2.0 | github.com/lambda-fairy/rust-errno |
| event-listener | 5.4.2 | Apache-2.0 OR MIT | github.com/smol-rs/event-listener |
| event-listener-strategy | 0.5.4 | Apache-2.0 OR MIT | github.com/smol-rs/event-listener-strategy |
| extended | 0.1.0 | MIT | github.com/depp/extended-rs |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 | github.com/sfackler/rust-fallible-iterator |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 | github.com/sfackler/fallible-streaming-iterator |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | github.com/smol-rs/fastrand |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | github.com/image-rs/fdeflate |
| field-offset | 0.3.6 | MIT OR Apache-2.0 | github.com/Diggsey/rust-field-offset |
| find-msvc-tools | 0.1.15 | MIT OR Apache-2.0 | github.com/rust-lang/cc-rs |
| flate2 | 1.1.10 | MIT OR Apache-2.0 | github.com/rust-lang/flate2-rs |
| fnv | 1.0.7 | Apache-2.0 / MIT | github.com/servo/rust-fnv |
| foldhash | 0.2.0 | Zlib | github.com/orlp/foldhash |
| foreign-types | 0.3.2 | MIT/Apache-2.0 | github.com/sfackler/foreign-types |
| foreign-types | 0.5.0 | MIT/Apache-2.0 | github.com/sfackler/foreign-types |
| foreign-types-macros | 0.2.4 | MIT/Apache-2.0 | github.com/sfackler/foreign-types |
| foreign-types-shared | 0.1.1 | MIT/Apache-2.0 | github.com/sfackler/foreign-types |
| foreign-types-shared | 0.3.1 | MIT/Apache-2.0 | github.com/sfackler/foreign-types |
| form_urlencoded | 1.2.2 | MIT OR Apache-2.0 | github.com/servo/rust-url |
| futures-channel | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-core | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-executor | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-io | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-lite | 2.6.1 | Apache-2.0 OR MIT | github.com/smol-rs/futures-lite |
| futures-macro | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-task | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/futures-rs |
| gdk | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gdk-pixbuf | 0.18.5 | MIT | github.com/gtk-rs/gtk-rs-core |
| gdk-pixbuf-sys | 0.18.0 | MIT | github.com/gtk-rs/gtk-rs-core |
| gdk-sys | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gdkwayland-sys | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gdkx11 | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gdkx11-sys | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| generic-array | 0.14.7 | MIT | github.com/fizyk20/generic-array.git |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | github.com/rust-random/getrandom |
| getrandom | 0.3.4 | MIT OR Apache-2.0 | github.com/rust-random/getrandom |
| getrandom | 0.4.3 | MIT OR Apache-2.0 | github.com/rust-random/getrandom |
| gif | 0.14.2 | MIT OR Apache-2.0 | github.com/image-rs/image-gif |
| gio | 0.18.4 | MIT | github.com/gtk-rs/gtk-rs-core |
| gio-sys | 0.18.1 | MIT | github.com/gtk-rs/gtk-rs-core |
| glib | 0.18.5 | MIT | github.com/gtk-rs/gtk-rs-core |
| glib-macros | 0.18.5 | MIT | github.com/gtk-rs/gtk-rs-core |
| glib-sys | 0.18.1 | MIT | github.com/gtk-rs/gtk-rs-core |
| glob | 0.3.4 | MIT OR Apache-2.0 | github.com/rust-lang/glob |
| gobject-sys | 0.18.0 | MIT | github.com/gtk-rs/gtk-rs-core |
| gtk | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gtk-sys | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| gtk3-macros | 0.18.2 | MIT | github.com/gtk-rs/gtk3-rs |
| hashbrown | 0.12.3 | MIT OR Apache-2.0 | github.com/rust-lang/hashbrown |
| hashbrown | 0.17.1 | MIT OR Apache-2.0 | github.com/rust-lang/hashbrown |
| hashlink | 0.12.2 | MIT OR Apache-2.0 | github.com/djc/hashlink |
| heck | 0.4.1 | MIT OR Apache-2.0 | github.com/withoutboats/heck |
| heck | 0.5.0 | MIT OR Apache-2.0 | github.com/withoutboats/heck |
| hermit-abi | 0.5.3 | MIT OR Apache-2.0 | github.com/hermit-os/hermit-rs |
| hex | 0.4.3 | MIT OR Apache-2.0 | github.com/KokaKiwi/rust-hex |
| html5ever | 0.39.0 | MIT OR Apache-2.0 | github.com/servo/html5ever |
| http | 1.5.0 | MIT OR Apache-2.0 | github.com/hyperium/http |
| http-body | 1.1.0 | MIT | github.com/hyperium/http-body |
| http-body-util | 0.1.5 | MIT | github.com/hyperium/http-body |
| http-range-header | 0.4.2 | MIT | github.com/MarcusGrass/parse-range-headers |
| httparse | 1.10.1 | MIT OR Apache-2.0 | github.com/seanmonstar/httparse |
| httpdate | 1.0.3 | MIT OR Apache-2.0 | github.com/pyfisch/httpdate |
| hyper | 1.12.0 | MIT | github.com/hyperium/hyper |
| hyper-util | 0.1.21 | MIT | github.com/hyperium/hyper-util |
| iana-time-zone | 0.1.65 | MIT OR Apache-2.0 | github.com/strawlab/iana-time-zone |
| iana-time-zone-haiku | 0.1.2 | MIT OR Apache-2.0 | github.com/strawlab/iana-time-zone |
| ico | 0.6.0 | MIT | github.com/mdsteele/rust-ico |
| icu_collections | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_locale_core | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_normalizer | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_normalizer_data | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_properties | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_properties_data | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| icu_provider | 2.4.0 | Unicode-3.0 | github.com/unicode-org/icu4x |
| ident_case | 1.0.1 | MIT/Apache-2.0 | github.com/TedDriggs/ident_case |
| idna | 1.1.0 | MIT OR Apache-2.0 | github.com/servo/rust-url/ |
| idna_adapter | 1.2.2 | Apache-2.0 OR MIT | github.com/hsivonen/idna_adapter |
| image | 0.25.10 | MIT OR Apache-2.0 | github.com/image-rs/image |
| image-webp | 0.2.4 | MIT OR Apache-2.0 | github.com/image-rs/image-webp |
| indexmap | 1.9.3 | Apache-2.0 OR MIT | github.com/bluss/indexmap |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | github.com/indexmap-rs/indexmap |
| infer | 0.22.0 | MIT | github.com/bojand/infer |
| ipnet | 2.12.2 | MIT OR Apache-2.0 | github.com/krisprice/ipnet |
| itoa | 1.0.18 | MIT OR Apache-2.0 | github.com/dtolnay/itoa |
| javascriptcore-rs | 1.1.2 | MIT | github.com/tauri-apps/javascriptcore-rs |
| javascriptcore-rs-sys | 1.1.1 | MIT | github.com/tauri-apps/javascriptcore-rs |
| jiff | 0.2.39 | Unlicense OR MIT | github.com/BurntSushi/jiff |
| jiff-core | 0.1.2 | Unlicense OR MIT | github.com/BurntSushi/jiff |
| jiff-static | 0.2.39 | Unlicense OR MIT | github.com/BurntSushi/jiff |
| jiff-tzdb | 0.1.9 | Unlicense OR MIT | github.com/BurntSushi/jiff |
| jiff-tzdb-platform | 0.1.3 | Unlicense OR MIT | github.com/BurntSushi/jiff |
| jni | 0.21.1 | MIT/Apache-2.0 | github.com/jni-rs/jni-rs |
| jni-sys | 0.3.1 | MIT OR Apache-2.0 | github.com/jni-rs/jni-sys |
| jni-sys | 0.4.1 | MIT OR Apache-2.0 | github.com/jni-rs/jni-sys |
| jni-sys-macros | 0.4.1 | MIT OR Apache-2.0 | github.com/jni-rs/jni-sys |
| js-sys | 0.3.107 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| json-patch | 4.2.0 | MIT/Apache-2.0 | github.com/idubrov/json-patch |
| jsonptr | 0.7.1 | MIT OR Apache-2.0 | github.com/chanced/jsonptr |
| keyboard-types | 0.8.3 | MIT OR Apache-2.0 | github.com/rust-windowing/keyboard-types |
| lazy_static | 1.5.1 | MIT OR Apache-2.0 | github.com/rust-lang-nursery/lazy-static.rs |
| libappindicator | 0.9.0 | Apache-2.0 OR MIT |  |
| libappindicator-sys | 0.9.0 | Apache-2.0 OR MIT |  |
| libc | 0.2.191 | MIT OR Apache-2.0 | github.com/rust-lang/libc |
| libdbus-sys | 0.2.7 | Apache-2.0/MIT | github.com/diwic/dbus-rs |
| libloading | 0.7.4 | ISC | github.com/nagisa/rust_libloading/ |
| libredox | 0.1.25 | MIT | gitlab.redox-os.org/redox-os/libredox.git |
| libsqlite3-sys | 0.39.1 | MIT | github.com/rusqlite/rusqlite |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | github.com/sunfishcode/linux-raw-sys |
| litemap | 0.8.3 | Unicode-3.0 | github.com/unicode-org/icu4x |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | github.com/Amanieu/parking_lot |
| lofty | 0.25.5 | MIT OR Apache-2.0 | github.com/Serial-ATA/lofty-rs |
| lofty_attr | 0.13.0 | MIT OR Apache-2.0 | github.com/Serial-ATA/lofty-rs |
| log | 0.4.35 | MIT OR Apache-2.0 | github.com/rust-lang/log |
| malloc_buf | 0.0.6 | MIT | github.com/SSheldon/malloc_buf |
| markup5ever | 0.39.0 | MIT OR Apache-2.0 | github.com/servo/html5ever |
| matchers | 0.2.0 | MIT | github.com/hawkw/matchers |
| matchit | 0.8.4 | MIT AND BSD-3-Clause | github.com/ibraheemdev/matchit |
| memchr | 2.8.3 | Unlicense OR MIT | github.com/BurntSushi/memchr |
| memoffset | 0.9.1 | MIT | github.com/Gilnaa/memoffset |
| mime | 0.3.18 | MIT OR Apache-2.0 | github.com/hyperium/mime |
| mime_guess | 2.0.5 | MIT | github.com/abonander/mime_guess |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| mio | 1.2.4 | MIT | github.com/tokio-rs/mio |
| miow | 0.6.1 | MIT OR Apache-2.0 | github.com/yoshuawuyts/miow |
| moxcms | 0.8.1 | BSD-3-Clause OR Apache-2.0 | github.com/awxkee/moxcms.git |
| muda | 0.20.0 | Apache-2.0 OR MIT | github.com/tauri-apps/muda |
| multiversion_no_op | 1.0.0 | Apache-2.0 OR MIT | github.com/hsivonen/multiversion_no_op |
| ndk | 0.9.0 | MIT OR Apache-2.0 | github.com/rust-mobile/ndk |
| ndk-context | 0.1.1 | MIT OR Apache-2.0 | github.com/rust-windowing/android-ndk-rs |
| ndk-sys | 0.6.0+11769913 | MIT OR Apache-2.0 | github.com/rust-mobile/ndk |
| new_debug_unreachable | 1.0.6 | MIT | github.com/mbrubeck/rust-debug-unreachable |
| nix | 0.31.3 | MIT | github.com/nix-rust/nix |
| nu-ansi-term | 0.50.3 | MIT | github.com/nushell/nu-ansi-term |
| num_enum | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | github.com/illicitonion/num_enum |
| num_enum_derive | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | github.com/illicitonion/num_enum |
| num_threads | 0.1.8 | MIT OR Apache-2.0 | github.com/jhpratt/num_threads |
| num-complex | 0.4.6 | MIT OR Apache-2.0 | github.com/rust-num/num-complex |
| num-conv | 0.2.2 | MIT OR Apache-2.0 | github.com/jhpratt/num-conv |
| num-integer | 0.1.47 | MIT OR Apache-2.0 | github.com/rust-num/num-integer |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | github.com/rust-num/num-traits |
| objc | 0.2.7 | MIT | github.com/SSheldon/rust-objc |
| objc2 | 0.6.5 | MIT | github.com/madsmtm/objc2 |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-cloud-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-data | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-image | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-location | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-core-text | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-encode | 4.1.0 | MIT | github.com/madsmtm/objc2 |
| objc2-exception-helper | 0.1.1 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-foundation | 0.3.2 | MIT | github.com/madsmtm/objc2 |
| objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-ui-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-user-notifications | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| objc2-web-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | github.com/madsmtm/objc2 |
| ogg_pager | 0.8.0 | MIT OR Apache-2.0 | github.com/Serial-ATA/lofty-rs |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | github.com/matklad/once_cell |
| option-ext | 0.2.0 | MPL-2.0 | github.com/soc/option-ext.git |
| ordered-stream | 0.2.0 | MIT OR Apache-2.0 | github.com/danieldg/ordered-stream |
| pango | 0.18.3 | MIT | github.com/gtk-rs/gtk-rs-core |
| pango-sys | 0.18.0 | MIT | github.com/gtk-rs/gtk-rs-core |
| parking | 2.2.1 | Apache-2.0 OR MIT | github.com/smol-rs/parking |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | github.com/Amanieu/parking_lot |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 | github.com/Amanieu/parking_lot |
| paste | 1.0.15 | MIT OR Apache-2.0 | github.com/dtolnay/paste |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | github.com/servo/rust-url/ |
| phf | 0.13.1 | MIT | github.com/rust-phf/rust-phf |
| phf_codegen | 0.13.1 | MIT | github.com/rust-phf/rust-phf |
| phf_generator | 0.13.1 | MIT | github.com/rust-phf/rust-phf |
| phf_macros | 0.13.1 | MIT | github.com/rust-phf/rust-phf |
| phf_shared | 0.13.1 | MIT | github.com/rust-phf/rust-phf |
| pin-project-lite | 0.2.17 | Apache-2.0 OR MIT | github.com/taiki-e/pin-project-lite |
| piper | 0.2.5 | MIT OR Apache-2.0 | github.com/smol-rs/piper |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | github.com/rust-lang/pkg-config-rs |
| plist | 1.10.3 | MIT | github.com/ebarnard/rust-plist/ |
| png | 0.18.1 | MIT OR Apache-2.0 | github.com/image-rs/image-png |
| polling | 3.11.0 | Apache-2.0 OR MIT | github.com/smol-rs/polling |
| portable-atomic | 1.15.0 | Apache-2.0 OR MIT | github.com/taiki-e/portable-atomic |
| portable-atomic-util | 0.2.8 | Apache-2.0 OR MIT | github.com/taiki-e/portable-atomic-util |
| potential_utf | 0.1.6 | Unicode-3.0 | github.com/unicode-org/icu4x |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 | github.com/jhpratt/powerfmt |
| ppv-lite86 | 0.2.21 | MIT OR Apache-2.0 | github.com/cryptocorrosion/cryptocorrosion |
| precomputed-hash | 0.1.1 | MIT | github.com/emilio/precomputed-hash |
| primal-check | 0.3.4 | MIT OR Apache-2.0 | github.com/huonw/primal |
| proc-macro-crate | 1.3.1 | MIT OR Apache-2.0 | github.com/bkchr/proc-macro-crate |
| proc-macro-crate | 2.0.2 | MIT OR Apache-2.0 | github.com/bkchr/proc-macro-crate |
| proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 | github.com/bkchr/proc-macro-crate |
| proc-macro-error | 1.0.4 | MIT OR Apache-2.0 | gitlab.com/CreepySkeleton/proc-macro-error |
| proc-macro-error-attr | 1.0.4 | MIT OR Apache-2.0 | gitlab.com/CreepySkeleton/proc-macro-error |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | github.com/dtolnay/proc-macro2 |
| pxfm | 0.1.30 | BSD-3-Clause OR Apache-2.0 | github.com/awxkee/pxfm |
| quick-error | 2.0.1 | MIT/Apache-2.0 | github.com/tailhook/quick-error |
| quick-xml | 0.42.0 | MIT | github.com/tafia/quick-xml |
| quote | 1.0.47 | MIT OR Apache-2.0 | github.com/dtolnay/quote |
| r-efi | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | github.com/r-efi/r-efi |
| r-efi | 6.0.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | github.com/r-efi/r-efi |
| rand | 0.9.5 | MIT OR Apache-2.0 | github.com/rust-random/rand |
| rand_chacha | 0.9.0 | MIT OR Apache-2.0 | github.com/rust-random/rand |
| rand_core | 0.9.5 | MIT OR Apache-2.0 | github.com/rust-random/rand |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | github.com/rust-windowing/raw-window-handle |
| rayon | 1.12.0 | MIT OR Apache-2.0 | github.com/rayon-rs/rayon |
| rayon-core | 1.13.0 | MIT OR Apache-2.0 | github.com/rayon-rs/rayon |
| redox_syscall | 0.5.18 | MIT | gitlab.redox-os.org/redox-os/syscall |
| redox_users | 0.5.3 | MIT | gitlab.redox-os.org/redox-os/users |
| ref-cast | 1.0.27 | MIT OR Apache-2.0 | github.com/dtolnay/ref-cast |
| ref-cast-impl | 1.0.27 | MIT OR Apache-2.0 | github.com/dtolnay/ref-cast |
| regex | 1.13.1 | MIT OR Apache-2.0 | github.com/rust-lang/regex |
| regex-automata | 0.4.18 | MIT OR Apache-2.0 | github.com/rust-lang/regex |
| regex-syntax | 0.8.11 | MIT OR Apache-2.0 | github.com/rust-lang/regex |
| reqwest | 0.13.5 | MIT OR Apache-2.0 | github.com/seanmonstar/reqwest |
| rfd | 0.17.2 | MIT | github.com/PolyMeilex/rfd |
| ring | 0.17.14 | Apache-2.0 AND ISC | github.com/briansmith/ring |
| rsqlite-vfs | 0.2.0 | MIT | github.com/Spxg/sqlite-wasm-rs |
| rusqlite | 0.41.1 | MIT | github.com/rusqlite/rusqlite |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 | github.com/djc/rustc-version-rs |
| rustc-hash | 2.1.3 | Apache-2.0 OR MIT | github.com/rust-lang/rustc-hash |
| rustfft | 6.4.1 | MIT OR Apache-2.0 | github.com/ejmahler/RustFFT |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | github.com/bytecodealliance/rustix |
| rustls | 0.23.46 | Apache-2.0 OR ISC OR MIT | github.com/rustls/rustls |
| rustls-pki-types | 1.15.1 | MIT OR Apache-2.0 | github.com/rustls/pki-types |
| rustls-webpki | 0.103.16 | ISC | github.com/rustls/webpki |
| rustversion | 1.0.23 | MIT OR Apache-2.0 | github.com/dtolnay/rustversion |
| ryu | 1.0.23 | Apache-2.0 OR BSL-1.0 | github.com/dtolnay/ryu |
| same-file | 1.0.6 | Unlicense/MIT | github.com/BurntSushi/same-file |
| schemars | 0.8.22 | MIT | github.com/GREsau/schemars |
| schemars | 0.9.0 | MIT | github.com/GREsau/schemars |
| schemars | 1.2.3 | MIT | github.com/GREsau/schemars |
| schemars_derive | 0.8.22 | MIT | github.com/GREsau/schemars |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | github.com/bluss/scopeguard |
| selectors | 0.38.0 | MPL-2.0 | github.com/servo/stylo |
| semver | 1.0.28 | MIT OR Apache-2.0 | github.com/dtolnay/semver |
| serde | 1.0.229 | MIT OR Apache-2.0 | github.com/serde-rs/serde |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | github.com/serde-rs/serde |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 | github.com/serde-rs/serde |
| serde_derive_internals | 0.29.1 | MIT OR Apache-2.0 | github.com/serde-rs/serde |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | github.com/serde-rs/json |
| serde_path_to_error | 0.1.20 | MIT OR Apache-2.0 | github.com/dtolnay/path-to-error |
| serde_repr | 0.1.21 | MIT OR Apache-2.0 | github.com/dtolnay/serde-repr |
| serde_spanned | 0.6.9 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| serde_spanned | 1.1.2 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| serde_urlencoded | 0.7.1 | MIT/Apache-2.0 | github.com/nox/serde_urlencoded |
| serde_with | 3.24.0 | MIT OR Apache-2.0 | github.com/jonasbb/serde_with/ |
| serde_with_macros | 3.24.0 | MIT OR Apache-2.0 | github.com/jonasbb/serde_with/ |
| serde-untagged | 0.1.9 | MIT OR Apache-2.0 | github.com/dtolnay/serde-untagged |
| serialize-to-javascript | 0.1.2 | MIT OR Apache-2.0 | github.com/chippers/serialize-to-javascript |
| serialize-to-javascript-impl | 0.1.2 | MIT OR Apache-2.0 | github.com/chippers/serialize-to-javascript |
| servo_arc | 0.4.3 | MIT OR Apache-2.0 | github.com/servo/stylo |
| sha1 | 0.10.7 | MIT OR Apache-2.0 | github.com/RustCrypto/hashes |
| sha1_smol | 1.0.1 | BSD-3-Clause | github.com/mitsuhiko/sha1-smol |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | github.com/RustCrypto/hashes |
| sharded-slab | 0.1.7 | MIT | github.com/hawkw/sharded-slab |
| shlex | 2.0.1 | MIT OR Apache-2.0 | github.com/comex/rust-shlex |
| signal-hook-registry | 1.4.8 | MIT OR Apache-2.0 | github.com/vorner/signal-hook |
| simd-adler32 | 0.3.10 | MIT | github.com/mcountryman/simd-adler32 |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 | github.com/rusticstuff/simdutf8 |
| siphasher | 1.0.4 | MIT OR Apache-2.0 | github.com/jedisct1/rust-siphash |
| slab | 0.4.12 | MIT | github.com/tokio-rs/slab |
| smallvec | 1.16.4 | MIT OR Apache-2.0 | github.com/servo/rust-smallvec |
| socket2 | 0.6.5 | MIT OR Apache-2.0 | github.com/rust-lang/socket2 |
| softbuffer | 0.4.8 | MIT OR Apache-2.0 | github.com/rust-windowing/softbuffer |
| soup3 | 0.5.0 | MIT | gitlab.gnome.org/World/Rust/soup3-rs |
| soup3-sys | 0.5.0 | MIT | gitlab.gnome.org/World/Rust/soup3-rs |
| souvlaki | 0.8.3 | MIT | github.com/Sinono3/souvlaki |
| sqlite-wasm-rs | 0.6.2 | MIT | github.com/Spxg/sqlite-wasm-rs |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 | github.com/storyyeller/stable_deref_trait |
| static_vcruntime | 3.0.0 | MIT OR Apache-2.0 OR Zlib | github.com/ChrisDenton/static_vcruntime |
| strength_reduce | 0.2.4 | MIT OR Apache-2.0 | github.com/ejmahler/strength_reduce |
| string_cache | 0.9.0 | MIT OR Apache-2.0 | github.com/servo/string-cache |
| string_cache_codegen | 0.6.1 | MIT OR Apache-2.0 | github.com/servo/string-cache |
| strsim | 0.11.1 | MIT | github.com/rapidfuzz/strsim-rs |
| subtle | 2.6.1 | BSD-3-Clause | github.com/dalek-cryptography/subtle |
| swift-rs | 1.0.9 | MIT OR Apache-2.0 | github.com/Brendonovich/swift-rs |
| symphonia | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-bundle-flac | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-bundle-mp3 | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-codec-aac | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-codec-alac | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-codec-pcm | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-codec-vorbis | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-core | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-format-isomp4 | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-format-ogg | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-format-riff | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-metadata | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| symphonia-utils-xiph | 0.5.5 | MPL-2.0 | github.com/pdeljanov/Symphonia |
| syn | 1.0.109 | MIT OR Apache-2.0 | github.com/dtolnay/syn |
| syn | 2.0.119 | MIT OR Apache-2.0 | github.com/dtolnay/syn |
| syn | 3.0.9 | MIT OR Apache-2.0 | github.com/dtolnay/syn |
| sync_wrapper | 1.0.2 | Apache-2.0 | github.com/Actyx/sync_wrapper |
| synstructure | 0.14.0 | MIT | github.com/mystor/synstructure |
| system-deps | 6.2.2 | MIT OR Apache-2.0 | github.com/gdesmott/system-deps |
| tao | 0.37.2 | Apache-2.0 | github.com/tauri-apps/tao |
| tao-macros | 0.1.4 | MIT OR Apache-2.0 | github.com/tauri-apps/tao |
| target-lexicon | 0.12.16 | Apache-2.0 WITH LLVM-exception | github.com/bytecodealliance/target-lexicon |
| tauri | 2.12.5 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-build | 2.7.4 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-codegen | 2.7.4 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-macros | 2.7.4 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-plugin | 2.7.2 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-plugin-dialog | 2.8.4 | Apache-2.0 OR MIT | github.com/tauri-apps/plugins-workspace |
| tauri-plugin-fs | 2.7.1 | Apache-2.0 OR MIT | github.com/tauri-apps/plugins-workspace |
| tauri-plugin-single-instance | 2.5.5 | Apache-2.0 OR MIT | github.com/tauri-apps/plugins-workspace |
| tauri-runtime | 2.12.2 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-runtime-wry | 2.12.3 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-utils | 2.10.2 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri |
| tauri-winres | 0.3.7 | MIT | github.com/tauri-apps/winres |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | github.com/Stebalien/tempfile |
| tendril | 0.5.1 | MIT OR Apache-2.0 | github.com/servo/html5ever |
| termcolor | 1.4.1 | Unlicense OR MIT | github.com/BurntSushi/termcolor |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | github.com/dtolnay/thiserror |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | github.com/dtolnay/thiserror |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 | github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 | github.com/dtolnay/thiserror |
| thread_local | 1.1.10 | MIT OR Apache-2.0 | github.com/Amanieu/thread_local-rs |
| time | 0.3.55 | MIT OR Apache-2.0 | github.com/time-rs/time |
| time-core | 0.1.9 | MIT OR Apache-2.0 | github.com/time-rs/time |
| time-macros | 0.2.32 | MIT OR Apache-2.0 | github.com/time-rs/time |
| tinystr | 0.8.5 | Unicode-3.0 | github.com/unicode-org/icu4x |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT | github.com/Lokathor/tinyvec |
| tokio | 1.54.1 | MIT | github.com/tokio-rs/tokio |
| tokio-macros | 2.7.2 | MIT | github.com/tokio-rs/tokio |
| tokio-stream | 0.1.19 | MIT | github.com/tokio-rs/tokio |
| tokio-tungstenite | 0.29.0 | MIT | github.com/snapview/tokio-tungstenite |
| tokio-util | 0.7.20 | MIT | github.com/tokio-rs/tokio |
| toml | 0.8.2 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_datetime | 0.6.3 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_datetime | 1.1.2+spec-1.1.0 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_edit | 0.19.15 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_edit | 0.20.2 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_edit | 0.25.18+spec-1.1.0 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_parser | 1.1.5+spec-1.1.0 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | github.com/toml-rs/toml |
| tower | 0.5.3 | MIT | github.com/tower-rs/tower |
| tower-http | 0.6.11 | MIT | github.com/tower-rs/tower-http |
| tower-layer | 0.3.3 | MIT | github.com/tower-rs/tower |
| tower-service | 0.3.3 | MIT | github.com/tower-rs/tower |
| tracing | 0.1.44 | MIT | github.com/tokio-rs/tracing |
| tracing-attributes | 0.1.31 | MIT | github.com/tokio-rs/tracing |
| tracing-core | 0.1.36 | MIT | github.com/tokio-rs/tracing |
| tracing-log | 0.2.0 | MIT | github.com/tokio-rs/tracing |
| tracing-subscriber | 0.3.23 | MIT | github.com/tokio-rs/tracing |
| transpose | 0.2.3 | MIT OR Apache-2.0 | github.com/ejmahler/transpose |
| tray-icon | 0.25.1 | MIT OR Apache-2.0 | github.com/tauri-apps/tray-icon |
| try-lock | 0.2.5 | MIT | github.com/seanmonstar/try-lock |
| ts-rs | 12.0.1 | MIT | github.com/Aleph-Alpha/ts-rs |
| ts-rs-macros | 12.0.1 | MIT | github.com/Aleph-Alpha/ts-rs |
| tungstenite | 0.29.0 | MIT OR Apache-2.0 | github.com/snapview/tungstenite-rs |
| typed-path | 0.13.0 | MIT OR Apache-2.0 | github.com/chipsenkbeil/typed-path |
| typeid | 1.0.3 | MIT OR Apache-2.0 | github.com/dtolnay/typeid |
| typenum | 1.20.1 | MIT OR Apache-2.0 | github.com/paholg/typenum |
| uds_windows | 1.2.1 | MIT | github.com/haraldh/rust_uds_windows |
| unicase | 2.10.0 | MIT OR Apache-2.0 | github.com/seanmonstar/unicase |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | github.com/dtolnay/unicode-ident |
| unicode-segmentation | 1.13.3 | MIT OR Apache-2.0 | github.com/unicode-rs/unicode-segmentation |
| untrusted | 0.9.0 | ISC | github.com/briansmith/untrusted |
| ureq | 2.12.1 | MIT OR Apache-2.0 | github.com/algesten/ureq |
| url | 2.5.8 | MIT OR Apache-2.0 | github.com/servo/rust-url |
| urlpattern | 0.6.0 | MIT | github.com/denoland/rust-urlpattern |
| utf_types | 1.0.0 | Apache-2.0 OR MIT | github.com/hsivonen/utf_types |
| utf8_iter | 1.1.0 | Apache-2.0 OR MIT | github.com/hsivonen/utf8_iter |
| uuid | 1.29.0 | Apache-2.0 OR MIT | github.com/uuid-rs/uuid |
| valuable | 0.1.1 | MIT | github.com/tokio-rs/valuable |
| vcpkg | 0.2.15 | MIT/Apache-2.0 | github.com/mcgoo/vcpkg-rs |
| version_check | 0.9.5 | MIT/Apache-2.0 | github.com/SergioBenitez/version_check |
| version-compare | 0.2.1 | MIT | gitlab.com/timvisee/version-compare |
| vswhom | 0.1.0 | MIT | github.com/nabijaczleweli/vswhom.rs |
| vswhom-sys | 0.1.3 | MIT | github.com/nabijaczleweli/vswhom-sys.rs |
| walkdir | 2.5.0 | Unlicense/MIT | github.com/BurntSushi/walkdir |
| want | 0.3.2 | MIT | github.com/seanmonstar/want |
| wasapi | 0.26.0 | MIT | github.com/HEnquist/wasapi-rs |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | github.com/bytecodealliance/wasi |
| wasip2 | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | github.com/bytecodealliance/wasi-rs |
| wasm-bindgen | 0.2.130 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen |
| wasm-bindgen-futures | 0.4.80 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures |
| wasm-bindgen-macro | 0.2.130 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| wasm-bindgen-macro-support | 0.2.130 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support |
| wasm-bindgen-shared | 0.2.130 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| wasm-streams | 0.5.0 | MIT OR Apache-2.0 | github.com/MattiasBuelens/wasm-streams/ |
| web_atoms | 0.2.6 | MIT OR Apache-2.0 | github.com/servo/html5ever |
| web-sys | 0.3.107 | MIT OR Apache-2.0 | github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| web-time | 1.1.0 | MIT OR Apache-2.0 | github.com/daxpedda/web-time |
| webkit2gtk | 2.0.2 | MIT | github.com/tauri-apps/webkit2gtk-rs |
| webkit2gtk-sys | 2.0.2 | MIT | github.com/tauri-apps/webkit2gtk-rs |
| webpki-roots | 0.26.11 | CDLA-Permissive-2.0 | github.com/rustls/webpki-roots |
| webpki-roots | 1.0.11 | CDLA-Permissive-2.0 | github.com/rustls/webpki-roots |
| webview2-com | 0.39.1 | MIT | github.com/wravery/webview2-rs |
| webview2-com-macros | 0.8.1 | MIT | github.com/wravery/webview2-rs |
| webview2-com-sys | 0.39.1 | MIT | github.com/wravery/webview2-rs |
| weezl | 0.1.12 | MIT OR Apache-2.0 | github.com/image-rs/weezl |
| winapi | 0.3.9 | MIT/Apache-2.0 | github.com/retep998/winapi-rs |
| winapi-i686-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 | github.com/retep998/winapi-rs |
| winapi-util | 0.1.11 | Unlicense OR MIT | github.com/BurntSushi/winapi-util |
| winapi-x86_64-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 | github.com/retep998/winapi-rs |
| window-vibrancy | 0.8.1 | Apache-2.0 OR MIT | github.com/tauri-apps/tauri-plugin-vibrancy |
| windows | 0.44.0 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows | 0.62.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_gnullvm | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_gnullvm | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_gnullvm | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_msvc | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_msvc | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_aarch64_msvc | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_gnu | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_gnu | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_gnu | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_gnullvm | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_gnullvm | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_msvc | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_msvc | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_i686_msvc | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnu | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnu | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnu | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnullvm | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnullvm | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_gnullvm | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_msvc | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows_x86_64_msvc | 0.53.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-sys | 0.45.0 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-sys | 0.52.0 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-sys | 0.60.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-targets | 0.42.2 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-targets | 0.53.5 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| windows-version | 0.1.7 | MIT OR Apache-2.0 | github.com/microsoft/windows-rs |
| winnow | 0.5.40 | MIT | github.com/winnow-rs/winnow |
| winnow | 1.0.5 | MIT | github.com/winnow-rs/winnow |
| winreg | 0.56.0 | MIT | github.com/gentoo90/winreg-rs |
| wit-bindgen | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | github.com/bytecodealliance/wit-bindgen |
| writeable | 0.6.4 | Unicode-3.0 | github.com/unicode-org/icu4x |
| wry | 0.57.1 | Apache-2.0 OR MIT | github.com/tauri-apps/wry |
| x11 | 2.21.0 | MIT | github.com/AltF02/x11-rs.git |
| x11-dl | 2.21.0 | MIT | github.com/AltF02/x11-rs.git |
| yoke | 0.8.4 | Unicode-3.0 | github.com/unicode-org/icu4x |
| yoke-derive | 0.8.4 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zbus | 5.19.0 | MIT | github.com/z-galaxy/zbus/ |
| zbus_macros | 5.19.0 | MIT | github.com/z-galaxy/zbus/ |
| zbus_names | 4.3.5 | MIT | github.com/z-galaxy/zbus/ |
| zcheapstr | 1.2.0 | MIT | github.com/z-galaxy/zcheapstr/ |
| zerocopy | 0.8.63 | BSD-2-Clause OR Apache-2.0 OR MIT | github.com/google/zerocopy |
| zerocopy-derive | 0.8.63 | BSD-2-Clause OR Apache-2.0 OR MIT | github.com/google/zerocopy |
| zerofrom | 0.1.8 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zerofrom-derive | 0.1.8 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zeroize | 1.9.1 | Apache-2.0 OR MIT | github.com/RustCrypto/utils |
| zerotrie | 0.2.5 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zerovec | 0.11.9 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zerovec-derive | 0.11.7 | Unicode-3.0 | github.com/unicode-org/icu4x |
| zip | 9.4.0 | MIT | github.com/zip-rs/zip2 |
| zlib-rs | 0.6.8 | Zlib | github.com/trifectatechfoundation/zlib-rs |
| zmij | 1.0.23 | MIT | github.com/dtolnay/zmij |
| zune-core | 0.5.3 | MIT OR Apache-2.0 OR Zlib | github.com/etemesi254/zune-image |
| zune-jpeg | 0.5.15 | MIT OR Apache-2.0 OR Zlib | github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
| zvariant | 5.15.1 | MIT | github.com/z-galaxy/zbus/ |
| zvariant_derive | 5.15.1 | MIT | github.com/z-galaxy/zbus/ |
| zvariant_utils | 4.2.0 | MIT | github.com/z-galaxy/zbus/ |
