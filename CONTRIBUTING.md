# Contributing to yt-dlp-pro

Thank you for considering contributing to **yt-dlp-pro**!

## Development Setup

1. Install **Rust** (`>= 1.97`, Edition 2024) via [rustup](https://rustup.rs/).
2. Ensure a C compiler is available (`clang` or `gcc` on macOS/Linux, MSVC Build Tools on Windows) for `rquickjs-sys`.
3. Clone your fork and verify the workspace builds:

```bash
cargo check --workspace
cargo test -p yt-dlp-pro -p ytdlp-net -p ytdlp-extractors -p ytdlp-utils
```

## Pull Request Checklist

- Format your code: `cargo fmt --all`
- Check lints: `cargo clippy --workspace --all-targets`
- Run relevant tests and ensure everything passes before opening a PR.
- Keep commits focused and include a brief summary of what changed and how it was tested.
- Avoid introducing Python or system OpenSSL runtime dependencies.

## License

By contributing to `yt-dlp-pro`, you agree that your contributions will be licensed under the [MIT License](LICENSE).
