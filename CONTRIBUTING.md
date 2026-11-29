# Contributing

Thanks for taking a look. Cindra is young and its internals move quickly, so
please open an issue before starting anything large.

## Setup

You need Rust 1.89 or newer.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
cargo run --release -p cindra-runtime --example demo
```

## Pull requests

- Keep each one to a single change.
- Add tests for behaviour you add or fix.
- Make sure tests, clippy and formatting are clean.
- Note user-visible changes under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).

## Design rules

Read [DESIGN.md](DESIGN.md). Pull requests are reviewed against it.

## AI policy

Cindra endorses [0rwx](https://0rwx.com/), a labelling system from
[No Boilerplate](https://noboilerplate.org/). The level isn't about which tool
you used, but how well you can scrutinise what it generated.

| Level | Meaning | Accepted |
| --- | --- | --- |
| `0` Hand made | AI can't read or write your work | Yes |
| `r` AI inspired | AI has read-only permissions | Yes |
| `w` AI collaboration | AI has read-write permissions | Yes |
| `x` AI made | You can no longer read your work | No |

- Label every pull request with its level, honestly.
- You are responsible for everything you submit. If you can't explain a change,
  don't send it.
- AI-assisted changes meet the same design rules, tests and review as any other.
- Write issues and review replies yourself, or say when AI drafted them.
- Only submit code you have the right to license to the project.

## Bugs and security

Open an issue for bugs. For security problems, see [SECURITY.md](SECURITY.md).

## License

Contributions are accepted under the license of the crate you change: MPL-2.0,
or GPL-3.0-only for `cindra-cli`.
