# Contributing

Thanks for helping improve this project. Read [AGENTS.md](AGENTS.md) first —
it lists the house rules, module conventions and common commands.

## Workflow

1. Install tools with `mise install` and run `mise run app` once to check your
   environment.
2. Create a branch and make a focused change.
3. Add or update tests at the public seam:
   - core behavior in `crates/core/tests/it.rs` (plus module unit tests),
   - UI behavior in `crates/app/tests/it.rs` with `#[gpui_kit::test]`.
4. Run `mise run quick` while iterating and `mise run check` before pushing.
   CI (`.github/workflows/ci.yml`) runs the same checks on push to `main`, on
   pull requests and on manual dispatch.
5. Use [Conventional Commits](https://www.conventionalcommits.org/) messages
   (`feat:`, `fix:`, `docs:`, `chore:`, ...).

## Pull request expectations

- No new clippy warnings: CI runs clippy with `-D warnings` over the whole
  workspace and all targets.
- Keep `crates/core` free of GPUI and of `crates/app` (ADR 0002).
- Keep app modules independent; wire new behavior in `crates/app/src/app.rs`.
- New user-facing actions go through the registry in
  `crates/app/src/actions.rs`, not ad-hoc bindings.
- Every file write goes through `app_core::fsio` and stays atomic.
- `gpui-kit` stays pinned exactly (`=1.1.0`) and `Cargo.lock` is updated in
  the same change. Do not add git fork patches; see `docs/upgrading.md`.
- Architectural decisions get an ADR in `docs/adr/`; GPUI pitfalls and their
  workarounds go into `docs/lessons.md`.

## Repository hygiene

- Do not commit `target/`, generated screenshots, local data directories or
  `mise.local.toml`.
- Secrets never belong in the repository; `SECURITY.md` explains reporting.

## Template maintenance

If you are working in the gpui-foundry template repository rather than a
generated project, the additional maintenance notes are in the "Template
maintenance" section of [AGENTS.md](AGENTS.md) (preset pruning rules, Liquid
placeholders, and the `.scratch/` issue tracker).
