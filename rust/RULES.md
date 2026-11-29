# Port Rules

User-confirmed behavioral rules preserved across every unit and agent.
(Managed via `rust-anything rules /Users/tawsifx/yt-dlp-rs --add "<rule>"`.)

- Match yt-dlp stdout, stderr, exit codes, and --dump-json structure on all recorded CLI cases; normalize only non-deterministic noise in cases, never in the port.
- Shell out to external ffmpeg/ffprobe binaries rather than embedding FFmpeg libraries.
- Never use `unsafe` unless minimal, isolated, and documented with a `// SAFETY:` comment; never use `unwrap`/`expect`/`panic!` on paths where the original returns or raises an error.
