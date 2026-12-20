# slim-cli

Command-line project generator for the `slimframework` Rust microframework.

```sh
cargo install slim-cli --version 0.1.1
slim new my-app
cd my-app
cargo run
```

The generated project uses the matching `slimframework` crate version when
installed from crates.io. A CLI built from a local checkout uses that
checkout's framework source when available.

See the [getting-started guide](https://auss.dev/slim-rust/GUIDE.html).

Licensed under the [MIT License](https://github.com/Sevyls/slim-rust/blob/main/LICENSE).
