# tile-undo

A prototype that asks: can you edit an image larger than the RAM budget and keep history branches at a reasonable disk cost?

**Status: early.** Tiles in RAM now match a plain image buffer in the tests (roadmap step 1). Undo branches, purge, saving and measuring are not finished. It is a library with no window.

## Run the tests

You need [Rust](https://www.rust-lang.org/tools/install).

```
cargo test
```

## More

- [Roadmap](ROADMAP.md) and [changelog](CHANGELOG.md)
- [Documentation](docs/index.md)

Licence: [MIT](LICENSE).
