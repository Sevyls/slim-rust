# API reference

The public Rust API is documented from the source with Rustdoc. The published
site includes that generated reference alongside this handbook:

- <a href="api/slim/index.html">slim core API</a>
- <a href="api/slim_view/index.html">slim-view API</a>

To generate and open the API documentation locally, run:

```sh
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --open
```

For the complete user guide, start with the [handbook](README.md).
