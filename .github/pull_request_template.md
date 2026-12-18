## Why

<!-- The problem or goal, and what changes for someone using Lena. -->

## What changed

<!-- 3 to 5 bullets about behaviour, not files. -->

## Screenshots

<!-- For visible changes: before and after, dark and light. Delete if not applicable. -->

## Testing

<!-- Commands run and their result. -->

## Checklist

- [ ] Title follows Conventional Commits (`feat:`, `fix:`, `docs:`, ...)
- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` are clean
- [ ] `cargo test --workspace` passes
- [ ] `cargo xtask snapshot` passes (if you have the reference images); references updated only for intended changes
- [ ] New UI text goes through `t!()` with keys in both `en.json` and `es.json` (see docs/i18n.md)
- [ ] CHANGELOG.md updated for user-facing changes
